//! Theme definitions: built-in themes, user theme files and VS Code imports.
//!
//! The format follows the Winc editor: a theme file names a built-in base,
//! states whether it is dark and overrides any subset of the color keys.
//! Unknown keys are tolerated so newer files keep loading in older builds.
//!
//! ```json
//! {
//!   "name": "My Theme",
//!   "base": "apicat-dark",
//!   "dark": true,
//!   "colors": { "accent": "#e4ae49" }
//! }
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};

/// The built-in light theme id.
pub const APICAT_LIGHT: &str = "apicat-light";
/// The built-in dark theme id.
pub const APICAT_DARK: &str = "apicat-dark";

/// The color keys of a theme file, in the order the template writes them.
pub const COLOR_KEYS: [&str; 12] = [
    "frame",
    "card",
    "panel",
    "text",
    "textMuted",
    "border",
    "borderStrong",
    "accent",
    "selection",
    "success",
    "error",
    "warning",
];

/// A parsed theme file. Unknown keys are ignored by serde.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeFile {
    pub name: Option<String>,
    pub base: Option<String>,
    pub dark: Option<bool>,
    pub colors: BTreeMap<String, String>,
}

/// One selectable theme: built-in or from the themes folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeEntry {
    pub id: String,
    pub name: String,
    pub dark: bool,
    /// The JSON file; `None` for built-ins.
    pub path: Option<PathBuf>,
}

/// Every color resolved to an opaque 0xRRGGBB value. `selection` stays
/// optional: without it the interface derives it from the accent color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedColors {
    pub frame: u32,
    pub card: u32,
    pub panel: u32,
    pub text: u32,
    pub text_muted: u32,
    pub border: u32,
    pub border_strong: u32,
    pub accent: u32,
    pub selection: Option<u32>,
    pub success: u32,
    pub danger: u32,
    pub warning: u32,
}

impl ResolvedColors {
    fn builtin(id: &str) -> Option<Self> {
        let id = legacy_theme_id(id);
        BUILTIN_THEMES
            .iter()
            .find(|theme| theme.id == id)
            .map(|theme| theme.colors)
    }

    fn as_map(&self) -> BTreeMap<String, String> {
        COLOR_KEYS
            .iter()
            .filter_map(|key| {
                let value = match *key {
                    "frame" => self.frame,
                    "card" => self.card,
                    "panel" => self.panel,
                    "text" => self.text,
                    "textMuted" => self.text_muted,
                    "border" => self.border,
                    "borderStrong" => self.border_strong,
                    "accent" => self.accent,
                    "selection" => self
                        .selection
                        .unwrap_or_else(|| mix(self.accent, self.frame, 0.22)),
                    "success" => self.success,
                    "error" => self.danger,
                    "warning" => self.warning,
                    _ => return None,
                };
                Some((key.to_string(), format!("#{value:06X}")))
            })
            .collect()
    }
}

/// One theme shipped with the app.
struct BuiltinTheme {
    id: &'static str,
    name: &'static str,
    dark: bool,
    colors: ResolvedColors,
}

/// Declares a built-in theme. The colors are taken from the official Bruno
/// theme of the same id; `selection` is left to the accent so selected text
/// stays readable in every palette.
macro_rules! builtin_theme {
    (
        $id:expr, $name:expr, $dark:expr,
        frame: $frame:expr, card: $card:expr, panel: $panel:expr,
        text: $text:expr, muted: $muted:expr,
        border: $border:expr, border_strong: $border_strong:expr,
        accent: $accent:expr, success: $success:expr,
        danger: $danger:expr, warning: $warning:expr $(,)?
    ) => {
        BuiltinTheme {
            id: $id,
            name: $name,
            dark: $dark,
            colors: ResolvedColors {
                frame: $frame,
                card: $card,
                panel: $panel,
                text: $text,
                text_muted: $muted,
                border: $border,
                border_strong: $border_strong,
                accent: $accent,
                selection: None,
                success: $success,
                danger: $danger,
                warning: $warning,
            },
        }
    };
}

/// The built-in themes, in the order the official app lists them: light
/// themes first, then dark ones. The ids follow the official theme ids; the
/// two defaults carry APICat ids, and settings saved under the historical
/// `bruno-` ids still resolve through the legacy alias. Colors are the
/// official palettes: frame = background.base, card = surface0, panel =
/// mantle, and the intents are the theme's success/warning/danger colors.
const BUILTIN_THEMES: [BuiltinTheme; 22] = [
    // Light.
    builtin_theme!(
        APICAT_LIGHT, "Light", false,
        frame: 0xffffff, card: 0xf1f1f1, panel: 0xf8f8f8,
        text: 0x343434, muted: 0x838383,
        border: 0xe5e5e5, border_strong: 0xcccccc,
        accent: 0xd37f17, success: 0x2e8a54,
        danger: 0xce4f3b, warning: 0xc67a10,
    ),
    builtin_theme!(
        "light-monochrome", "Light Monochrome", false,
        frame: 0xffffff, card: 0xeaeaea, panel: 0xf8f8f8,
        text: 0x343434, muted: 0x838383,
        border: 0xe5e5e5, border_strong: 0xcbcbcb,
        accent: 0x525252, success: 0x525252,
        danger: 0x404040, warning: 0x666666,
    ),
    builtin_theme!(
        "light-pastel", "Light Pastel", false,
        frame: 0xfdfaf7, card: 0xe2dbd1, panel: 0xf7f4ef,
        text: 0x2b2f3a, muted: 0x6e7380,
        border: 0xe2dbd1, border_strong: 0xd3cabc,
        accent: 0xd16c6c, success: 0x3c9d7c,
        danger: 0xc75b63, warning: 0xdd8a52,
    ),
    builtin_theme!(
        "catppuccin-latte", "Catppuccin Latte", false,
        frame: 0xeff1f5, card: 0xccd0da, panel: 0xe6e9ef,
        text: 0x4c4f69, muted: 0x6c6f85,
        border: 0xbcc0cc, border_strong: 0xacb0be,
        accent: 0x8839ef, success: 0x40a02b,
        danger: 0xd20f39, warning: 0xfe640b,
    ),
    builtin_theme!(
        "gruvbox-light-soft", "Gruvbox Light Soft", false,
        frame: 0xf2e5bc, card: 0xebdbb2, panel: 0xf2e5bc,
        text: 0x3c3836, muted: 0x665c54,
        border: 0xd5c4a1, border_strong: 0xbdae93,
        accent: 0xd79921, success: 0x79740e,
        danger: 0x9d0006, warning: 0xaf3a03,
    ),
    builtin_theme!(
        "gruvbox-light-medium", "Gruvbox Light Medium", false,
        frame: 0xfbf1c7, card: 0xebdbb2, panel: 0xfbf1c7,
        text: 0x3c3836, muted: 0x665c54,
        border: 0xd5c4a1, border_strong: 0xbdae93,
        accent: 0xd79921, success: 0x79740e,
        danger: 0x9d0006, warning: 0xaf3a03,
    ),
    builtin_theme!(
        "gruvbox-light-hard", "Gruvbox Light Hard", false,
        frame: 0xf9f5d7, card: 0xebdbb2, panel: 0xf9f5d7,
        text: 0x3c3836, muted: 0x665c54,
        border: 0xd5c4a1, border_strong: 0xbdae93,
        accent: 0xd79921, success: 0x79740e,
        danger: 0x9d0006, warning: 0xaf3a03,
    ),
    builtin_theme!(
        "vscode-light", "VS Code Light", false,
        frame: 0xffffff, card: 0xdddddd, panel: 0xf3f3f3,
        text: 0x000000, muted: 0x6e7681,
        border: 0xe5e5e5, border_strong: 0xd4d4d4,
        accent: 0x007acc, success: 0x098658,
        danger: 0xcd3131, warning: 0x795e26,
    ),
    builtin_theme!(
        "cyberdream-light", "Cyberdream Light", false,
        frame: 0xffffff, card: 0xdbdbdb, panel: 0xeaeaea,
        text: 0x16181a, muted: 0x5f6878,
        border: 0xcbcbcb, border_strong: 0xacacac,
        accent: 0x008c99, success: 0x008b0c,
        danger: 0xd11500, warning: 0xd17c00,
    ),
    // Dark.
    builtin_theme!(
        APICAT_DARK, "Dark", true,
        frame: 0x1a1a1a, card: 0x26292b, panel: 0x222224,
        text: 0xcccccc, muted: 0xaaaaaa,
        border: 0x333333, border_strong: 0x444444,
        accent: 0xe4ae49, success: 0x73e89a,
        danger: 0xda462f, warning: 0xf6ab79,
    ),
    builtin_theme!(
        "dark-monochrome", "Dark Monochrome", true,
        frame: 0x1e1e1e, card: 0x3d3d3d, panel: 0x252526,
        text: 0xd4d4d4, muted: 0x858585,
        border: 0x444444, border_strong: 0x666666,
        accent: 0xa3a3a3, success: 0xa3a3a3,
        danger: 0xc0c0c0, warning: 0xb0b0b0,
    ),
    builtin_theme!(
        "dark-pastel", "Dark Pastel", true,
        frame: 0x1a1625, card: 0x352e4d, panel: 0x1f1a2e,
        text: 0xe8e0f0, muted: 0xa89fc4,
        border: 0x453d5c, border_strong: 0x5c5478,
        accent: 0xf0a6ca, success: 0x7dd3a8,
        danger: 0xf0887d, warning: 0xf0b87d,
    ),
    builtin_theme!(
        "catppuccin-frappe", "Catppuccin Frappé", true,
        frame: 0x303446, card: 0x414559, panel: 0x292c3c,
        text: 0xc6d0f5, muted: 0xa5adce,
        border: 0x51576d, border_strong: 0x626880,
        accent: 0xca9ee6, success: 0xa6d189,
        danger: 0xe78284, warning: 0xef9f76,
    ),
    builtin_theme!(
        "catppuccin-macchiato", "Catppuccin Macchiato", true,
        frame: 0x24273a, card: 0x363a4f, panel: 0x1e2030,
        text: 0xcad3f5, muted: 0xa5adcb,
        border: 0x494d64, border_strong: 0x5b6078,
        accent: 0xc6a0f6, success: 0xa6da95,
        danger: 0xed8796, warning: 0xf5a97f,
    ),
    builtin_theme!(
        "catppuccin-mocha", "Catppuccin Mocha", true,
        frame: 0x1e1e2e, card: 0x313244, panel: 0x181825,
        text: 0xcdd6f4, muted: 0xa6adc8,
        border: 0x45475a, border_strong: 0x585b70,
        accent: 0xcba6f7, success: 0xa6e3a1,
        danger: 0xf38ba8, warning: 0xfab387,
    ),
    builtin_theme!(
        "gruvbox-dark-soft", "Gruvbox Dark Soft", true,
        frame: 0x32302f, card: 0x3c3836, panel: 0x32302f,
        text: 0xebdbb2, muted: 0xbdae93,
        border: 0x3c3836, border_strong: 0x504945,
        accent: 0xd79921, success: 0xb8bb26,
        danger: 0xfb4934, warning: 0xfe8019,
    ),
    builtin_theme!(
        "gruvbox-dark-medium", "Gruvbox Dark Medium", true,
        frame: 0x282828, card: 0x32302f, panel: 0x282828,
        text: 0xebdbb2, muted: 0xbdae93,
        border: 0x3c3836, border_strong: 0x504945,
        accent: 0xd79921, success: 0xb8bb26,
        danger: 0xfb4934, warning: 0xfe8019,
    ),
    builtin_theme!(
        "gruvbox-dark-hard", "Gruvbox Dark Hard", true,
        frame: 0x1d2021, card: 0x282828, panel: 0x1d2021,
        text: 0xebdbb2, muted: 0xbdae93,
        border: 0x3c3836, border_strong: 0x504945,
        accent: 0xd79921, success: 0xb8bb26,
        danger: 0xfb4934, warning: 0xfe8019,
    ),
    builtin_theme!(
        "nord", "Nord", true,
        frame: 0x2e3440, card: 0x434c5e, panel: 0x3b4252,
        text: 0xd8dee9, muted: 0x7b88a1,
        border: 0x434c5e, border_strong: 0x4c566a,
        accent: 0x88c0d0, success: 0xa3be8c,
        danger: 0xbf616a, warning: 0xd08770,
    ),
    builtin_theme!(
        "dracula", "Dracula", true,
        frame: 0x282a36, card: 0x343746, panel: 0x21222c,
        text: 0xf8f8f2, muted: 0x6272a4,
        border: 0x343746, border_strong: 0x44475a,
        accent: 0xbd93f9, success: 0x50fa7b,
        danger: 0xff5555, warning: 0xffb86c,
    ),
    builtin_theme!(
        "vscode-dark", "VS Code Dark", true,
        frame: 0x1e1e1e, card: 0x3c3c3c, panel: 0x252526,
        text: 0xd4d4d4, muted: 0x808080,
        border: 0x454545, border_strong: 0x5a5a5a,
        accent: 0x007acc, success: 0x4ec9b0,
        danger: 0xf14c4c, warning: 0xce9178,
    ),
    builtin_theme!(
        "cyberdream-dark", "Cyberdream Dark", true,
        frame: 0x16181a, card: 0x26292d, panel: 0x1e2124,
        text: 0xffffff, muted: 0x7b8496,
        border: 0x2d3136, border_strong: 0x3c4048,
        accent: 0x5ef1ff, success: 0x5eff6c,
        danger: 0xff6e5e, warning: 0xffbd5e,
    ),
];

/// The default built-in id for an appearance.
pub fn default_id(dark: bool) -> &'static str {
    if dark {
        APICAT_DARK
    } else {
        APICAT_LIGHT
    }
}

/// The themes folder next to the settings file.
pub fn themes_dir() -> PathBuf {
    crate::paths::app_data_dir().join("themes")
}

/// All selectable themes for an appearance: built-ins first, then user files.
pub fn entries(set: &ThemeSet, dark: bool) -> Vec<ThemeEntry> {
    let mut list: Vec<ThemeEntry> = BUILTIN_THEMES
        .iter()
        .filter(|theme| theme.dark == dark)
        .map(|theme| builtin_entry(theme.id))
        .collect();
    for (path, file) in &set.user {
        let effective_dark = file
            .dark
            .unwrap_or_else(|| file.base.as_deref().and_then(builtin_dark).unwrap_or(dark));
        if effective_dark != dark {
            continue;
        }
        let id = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("theme");
        list.push(ThemeEntry {
            id: id.to_string(),
            name: file.name.clone().unwrap_or_else(|| id.to_string()),
            dark: effective_dark,
            path: Some(path.clone()),
        });
    }
    list
}

/// Settings saved before the rename carry the old `bruno-light` /
/// `bruno-dark` ids; they still resolve to the renamed defaults.
fn legacy_theme_id(id: &str) -> &str {
    match id {
        "bruno-light" => "apicat-light",
        "bruno-dark" => "apicat-dark",
        _ => id,
    }
}

fn builtin_dark(id: &str) -> Option<bool> {
    let id = legacy_theme_id(id);
    BUILTIN_THEMES
        .iter()
        .find(|theme| theme.id == id)
        .map(|theme| theme.dark)
}

fn builtin_entry(id: &str) -> ThemeEntry {
    let id = legacy_theme_id(id);
    match BUILTIN_THEMES.iter().find(|theme| theme.id == id) {
        Some(theme) => ThemeEntry {
            id: theme.id.to_string(),
            name: theme.name.to_string(),
            dark: theme.dark,
            path: None,
        },
        None => ThemeEntry {
            id: id.to_string(),
            name: id.to_string(),
            dark: false,
            path: None,
        },
    }
}

/// The user themes found in the themes folder. Broken files are skipped.
#[derive(Debug, Clone, Default)]
pub struct ThemeSet {
    pub user: Vec<(PathBuf, ThemeFile)>,
}

impl ThemeSet {
    pub fn load(dir: &Path) -> Self {
        let mut user = Vec::new();
        if let Ok(files) = fs::read_dir(dir) {
            let mut paths: Vec<PathBuf> = files
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
                })
                .collect();
            paths.sort();
            for path in paths {
                match fs::read_to_string(&path) {
                    Ok(text) => {
                        match serde_json::from_str::<ThemeFile>(&strip_json_comments(&text)) {
                            Ok(file) => user.push((path, file)),
                            Err(_) => continue,
                        }
                    }
                    Err(_) => continue,
                }
            }
        }
        Self { user }
    }

    /// Resolves a theme id to colors. Unknown ids fall back to the default
    /// built-in for the requested appearance.
    pub fn resolve(&self, id: &str, dark: bool) -> ResolvedColors {
        if let Some((_, file)) = self
            .user
            .iter()
            .find(|(path, _)| path.file_stem().and_then(|s| s.to_str()) == Some(id))
        {
            return resolve_colors(file, dark);
        }
        ResolvedColors::builtin(id)
            .unwrap_or_else(|| ResolvedColors::builtin(default_id(dark)).expect("default exists"))
    }

    /// The entry for an id, if known.
    pub fn entry(&self, id: &str, dark: bool) -> ThemeEntry {
        let id = legacy_theme_id(id);
        entries(self, dark)
            .into_iter()
            .find(|entry| entry.id == id)
            .unwrap_or_else(|| builtin_entry(default_id(dark)))
    }
}

/// Resolves one theme file: start from its base (or the default for its
/// appearance) and apply the colors it sets.
pub fn resolve_colors(file: &ThemeFile, dark_fallback: bool) -> ResolvedColors {
    let dark = file.dark.unwrap_or(dark_fallback);
    let mut colors = file
        .base
        .as_deref()
        .and_then(ResolvedColors::builtin)
        .unwrap_or_else(|| ResolvedColors::builtin(default_id(dark)).expect("default exists"));
    for (key, value) in &file.colors {
        let Some(color) = parse_hex(value) else {
            continue;
        };
        match key.as_str() {
            "frame" => colors.frame = color,
            "card" => colors.card = color,
            "panel" => colors.panel = color,
            "text" => colors.text = color,
            "textMuted" => colors.text_muted = color,
            "border" => colors.border = color,
            "borderStrong" => colors.border_strong = color,
            "accent" => colors.accent = color,
            "selection" => colors.selection = Some(color),
            "success" => colors.success = color,
            "error" => colors.danger = color,
            "warning" => colors.warning = color,
            _ => {}
        }
    }
    colors
}

/// Parses `#RGB` and `#RRGGBB`; the `#` is required, as in Winc.
pub fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    if !matches!(digits.len(), 3 | 6) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(digits, 16).ok()?;
    if digits.len() == 6 {
        return Some(rgb);
    }
    let red = (rgb >> 8) * 17;
    let green = ((rgb >> 4) & 0xf) * 17;
    let blue = (rgb & 0xf) * 17;
    Some((red << 16) | (green << 8) | blue)
}

/// Parses `#RGB`, `#RRGGBB` and `#RRGGBBAA`, compositing alpha over `bottom`.
pub fn parse_hex_over(text: &str, bottom: u32) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    if !matches!(digits.len(), 3 | 4 | 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let long = digits.len() >= 6;
    let byte = |index: usize| -> Option<u32> {
        if long {
            u32::from_str_radix(&digits[index * 2..index * 2 + 2], 16).ok()
        } else {
            u32::from_str_radix(&digits[index..index + 1], 16)
                .ok()
                .map(|n| n * 17)
        }
    };
    let red = byte(0)?;
    let green = byte(1)?;
    let blue = byte(2)?;
    let alpha = if matches!(digits.len(), 4 | 8) {
        byte(3)?
    } else {
        255
    };
    if alpha == 255 {
        return Some((red << 16) | (green << 8) | blue);
    }
    Some(mix(
        (red << 16) | (green << 8) | blue,
        bottom,
        alpha as f32 / 255.0,
    ))
}

/// Blends two opaque colors: `top` at `alpha` over `bottom`.
pub fn mix(top: u32, bottom: u32, alpha: f32) -> u32 {
    let channel = |color: u32, shift: u32| ((color >> shift) & 0xff) as f32;
    let blend = |shift: u32| -> u32 {
        let value = channel(top, shift) * alpha + channel(bottom, shift) * (1.0 - alpha);
        value.round().clamp(0.0, 255.0) as u32
    };
    (blend(16) << 16) | (blend(8) << 8) | blend(0)
}

/// Removes `//` and `/* */` comments, keeping string contents intact.
pub fn strip_json_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(current) = chars.next() {
        if in_string {
            out.push(current);
            if escaped {
                escaped = false;
            } else if current == '\\' {
                escaped = true;
            } else if current == '"' {
                in_string = false;
            }
            continue;
        }
        if current == '"' {
            in_string = true;
            out.push(current);
            continue;
        }
        if current == '/' {
            match chars.peek() {
                Some('/') => {
                    for skipped in chars.by_ref() {
                        if skipped == '\n' {
                            out.push('\n');
                            break;
                        }
                    }
                    continue;
                }
                Some('*') => {
                    chars.next();
                    while let Some(skipped) = chars.next() {
                        if skipped == '*' && chars.peek() == Some(&'/') {
                            chars.next();
                            break;
                        }
                    }
                    continue;
                }
                _ => {}
            }
        }
        out.push(current);
    }
    out
}

/// The theme file contents for `name`, based on `base_id`: every color is
/// written out, so editing one line changes exactly that color.
pub fn template(name: &str, base_id: &str) -> String {
    let dark = builtin_dark(base_id).unwrap_or(false);
    let colors = ResolvedColors::builtin(base_id)
        .unwrap_or_else(|| ResolvedColors::builtin(default_id(dark)).expect("default exists"))
        .as_map();
    let mut lines = vec![
        "{".to_string(),
        format!("  \"name\": {},", serde_json::json!(name).to_string()),
        format!("  \"base\": \"{base_id}\","),
        format!("  \"dark\": {dark},"),
        "  \"colors\": {".to_string(),
    ];
    let count = COLOR_KEYS.len();
    for (index, key) in COLOR_KEYS.iter().enumerate() {
        let value = colors.get(*key).map(String::as_str).unwrap_or("#000000");
        let comma = if index + 1 == count { "" } else { "," };
        lines.push(format!("    \"{key}\": \"{value}\"{comma}"));
    }
    lines.push("  }".to_string());
    lines.push("}".to_string());
    lines.join("\n") + "\n"
}

/// A unique file id in `dir`: `my-theme`, then `my-theme-2` and so on.
fn free_id(dir: &Path, stem: &str) -> String {
    if !dir.join(format!("{stem}.json")).exists() {
        return stem.to_string();
    }
    for index in 2..1000 {
        let id = format!("{stem}-{index}");
        if !dir.join(format!("{id}.json")).exists() {
            return id;
        }
    }
    format!("{stem}-{}", std::process::id())
}

/// Writes a new theme file based on `base_id` and returns its id and path.
pub fn create_theme_file(dir: &Path, name: &str, base_id: &str) -> Result<(String, PathBuf)> {
    let id = free_id(dir, "my-theme");
    let path = dir.join(format!("{id}.json"));
    fs::create_dir_all(dir)?;
    fs::write(&path, template(name, base_id))
        .with_context(|| format!("writing {}", path.display()))?;
    Ok((id, path))
}

/// A VS Code theme imported into the themes folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedTheme {
    pub id: String,
    pub name: String,
    pub dark: bool,
    /// Keys that were understood; the rest were ignored.
    pub skipped: usize,
}

/// Imports a VS Code color theme file. Follows `include` chains, flattens
/// `colors` and writes a standalone theme file into `dir`.
pub fn import_vscode(path: &Path, dir: &Path) -> Result<ImportedTheme> {
    const BYTE_LIMIT: usize = 16 * 1024 * 1024;
    let mut budget = BYTE_LIMIT;
    let mut layers = Layers::default();
    let mut parents = Vec::new();
    layers.load(path, &mut parents, &mut budget)?;
    if layers.colors.is_empty() {
        return Err(anyhow!("{}: no colors found", path.display()));
    }
    let dark = layers.kind.as_deref() != Some("light");
    let frame = layers
        .colors
        .get("editor.background")
        .and_then(|value| value.as_str())
        .and_then(|hex| parse_hex_over(hex, 0x000000))
        .unwrap_or_else(|| {
            ResolvedColors::builtin(default_id(dark))
                .expect("default exists")
                .frame
        });
    let take = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|key| layers.colors.get(*key))
            .and_then(|value| value.as_str())
            .map(str::to_owned)
    };
    let over_frame = |hex: &Option<String>| -> Option<u32> {
        hex.as_deref()
            .and_then(|value| parse_hex_over(value, frame))
    };
    let mut colors = BTreeMap::new();
    let mut set = |key: &str, hex: &Option<String>| {
        if let Some(color) = over_frame(hex) {
            colors.insert(key.to_string(), format!("#{color:06X}"));
        }
    };
    set("frame", &take(&["editor.background"]));
    set("card", &take(&["editor.background"]));
    set(
        "panel",
        &take(&["sideBar.background", "activityBar.background"]),
    );
    set("text", &take(&["editor.foreground", "foreground"]));
    set(
        "textMuted",
        &take(&["editorLineNumber.foreground", "descriptionForeground"]),
    );
    set("border", &take(&["panel.border", "editorGroup.border"]));
    set(
        "borderStrong",
        &take(&["editorWidget.border", "contrastBorder"]),
    );
    set(
        "accent",
        &take(&["focusBorder", "button.background", "tab.activeBorderTop"]),
    );
    set("selection", &take(&["editor.selectionBackground"]));
    set(
        "error",
        &take(&["errorForeground", "editorError.foreground"]),
    );
    set("warning", &take(&["editorWarning.foreground"]));
    set(
        "success",
        &take(&[
            "testing.iconPassed",
            "terminal.ansiGreen",
            "gitDecoration.addedResourceForeground",
        ]),
    );
    let mapped = colors.len();
    let skipped = layers.colors.len().saturating_sub(mapped);
    let name = layers.name.clone().unwrap_or_else(|| {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("Imported")
            .to_string()
    });
    let stem: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_lowercase();
    let stem = if stem.is_empty() {
        "imported".to_string()
    } else {
        stem
    };
    let id = free_id(dir, &stem);
    let target = dir.join(format!("{id}.json"));
    let file = ThemeFile {
        name: Some(name.clone()),
        base: Some(default_id(dark).to_string()),
        dark: Some(dark),
        colors,
    };
    fs::create_dir_all(dir)?;
    fs::write(&target, serde_json::to_string_pretty(&file)?)
        .with_context(|| format!("writing {}", target.display()))?;
    Ok(ImportedTheme {
        id,
        name,
        dark,
        skipped,
    })
}

#[derive(Default)]
struct Layers {
    colors: BTreeMap<String, serde_json::Value>,
    kind: Option<String>,
    name: Option<String>,
}

impl Layers {
    fn load(&mut self, path: &Path, parents: &mut Vec<PathBuf>, budget: &mut usize) -> Result<()> {
        if parents.len() >= 16 || parents.iter().any(|seen| seen == path) {
            return Err(anyhow!("include chain too deep at {}", path.display()));
        }
        let metadata = fs::metadata(path).with_context(|| path.display().to_string())?;
        if !metadata.is_file() {
            return Err(anyhow!("{} is not a file", path.display()));
        }
        let size = metadata.len();
        if size > *budget as u64 {
            return Err(anyhow!("{} is too large", path.display()));
        }
        // The check above bounds `size` by the 16 MiB budget, so the cast to
        // usize cannot truncate on 32-bit targets.
        *budget -= size as usize;
        let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
        let value: serde_json::Value = serde_json::from_str(&strip_json_comments(&text))
            .with_context(|| format!("parsing {}", path.display()))?;
        let object = value
            .as_object()
            .ok_or_else(|| anyhow!("{}: not an object", path.display()))?;
        if !object.contains_key("include")
            && !object.contains_key("colors")
            && !object.contains_key("tokenColors")
        {
            return Err(anyhow!("{}: not a VS Code theme file", path.display()));
        }
        if let Some(include) = object.get("include").and_then(|value| value.as_str()) {
            let child = Path::new(include);
            if child.is_absolute()
                || Path::new(include)
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir))
            {
                return Err(anyhow!("{}: unsafe include path", path.display()));
            }
            let base = path.parent().unwrap_or(Path::new("."));
            parents.push(path.to_path_buf());
            self.load(&base.join(child), parents, budget)?;
            parents.pop();
        }
        if let Some(colors) = object.get("colors").and_then(|value| value.as_object()) {
            for (key, value) in colors {
                self.colors.insert(key.clone(), value.clone());
            }
        }
        if let Some(kind) = object.get("type").and_then(|value| value.as_str()) {
            self.kind = Some(kind.to_string());
        }
        if let Some(name) = object.get("name").and_then(|value| value.as_str()) {
            self.name = Some(name.to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_short_and_long_hex() {
        assert_eq!(parse_hex("#fff"), Some(0xffffff));
        assert_eq!(parse_hex("#d37f17"), Some(0xd37f17));
        assert_eq!(parse_hex("d37f17"), None);
        assert_eq!(parse_hex("#12345"), None);
    }

    #[test]
    fn strips_comments_but_keeps_strings() {
        let text = r##"{
            // a line comment with "quotes"
            /* block
               comment */
            "name": "kept // intact",
            "base": "apicat-dark",
            "colors": { "accent": "#e4ae49" }
        }"##;
        let clean = strip_json_comments(text);
        let file: ThemeFile = serde_json::from_str(&clean).expect("parses");
        assert_eq!(file.name.as_deref(), Some("kept // intact"));
        assert_eq!(file.base.as_deref(), Some("apicat-dark"));
    }

    #[test]
    fn resolves_overrides_on_top_of_base() {
        let file = ThemeFile {
            name: Some("Test".into()),
            base: Some(APICAT_DARK.into()),
            dark: Some(true),
            colors: BTreeMap::from([("accent".to_string(), "#123456".to_string())]),
        };
        let colors = resolve_colors(&file, false);
        assert_eq!(colors.accent, 0x123456);
        assert_eq!(colors.frame, 0x1a1a1a);
        assert_eq!(colors.selection, None);
    }

    #[test]
    fn ships_the_official_theme_set() {
        let set = ThemeSet::default();
        let light = entries(&set, false);
        let dark = entries(&set, true);
        assert_eq!(light.len(), 9);
        assert_eq!(dark.len(), 13);
        assert!(light.iter().all(|entry| !entry.dark));
        assert!(dark.iter().all(|entry| entry.dark));
        for entry in light.iter().chain(&dark) {
            assert!(!entry.name.is_empty());
            assert!(BUILTIN_THEMES.iter().any(|theme| theme.id == entry.id));
        }
        assert!(light.iter().any(|entry| entry.name == "Catppuccin Latte"));
        assert!(dark.iter().any(|entry| entry.name == "Catppuccin Mocha"));
        assert!(dark.iter().any(|entry| entry.name == "Dracula"));
        assert!(dark.iter().any(|entry| entry.name == "Nord"));
        assert_eq!(set.entry("nord", true).name, "Nord");
    }

    #[test]
    fn template_round_trips_to_the_same_colors() {
        let text = template("Round Trip", APICAT_LIGHT);
        let file: ThemeFile = serde_json::from_str(&text).expect("template parses");
        let colors = resolve_colors(&file, false);
        let source = ResolvedColors::builtin(APICAT_LIGHT).expect("exists");
        let template_colors = resolve_colors(
            &ThemeFile {
                base: Some(APICAT_LIGHT.into()),
                ..file
            },
            false,
        );
        assert_eq!(template_colors.accent, source.accent);
        assert_eq!(colors.frame, source.frame);
    }

    #[test]
    fn composites_alpha_colors() {
        assert_eq!(parse_hex_over("#ffffff", 0x000000), Some(0xffffff));
        let half = parse_hex_over("#80808080", 0x000000).expect("parses");
        let gray = 0x80;
        let expected = (gray as f32 * 0.5).round() as u32;
        assert_eq!((half >> 16) & 0xff, expected);
    }
}
