//! Theme definitions: built-in themes, user theme files and VS Code imports.
//!
//! The format follows the Winc editor: a theme file names a built-in base,
//! states whether it is dark and overrides any subset of the color keys.
//! Unknown keys are tolerated so newer files keep loading in older builds.
//!
//! ```json
//! {
//!   "name": "My Theme",
//!   "base": "bruno-dark",
//!   "dark": true,
//!   "colors": { "accent": "#e4ae49" }
//! }
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};

use crate::settings::Settings;

/// The built-in light theme id.
pub const BRUNO_LIGHT: &str = "bruno-light";
/// The built-in dark theme id.
pub const BRUNO_DARK: &str = "bruno-dark";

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
        const LIGHT: ResolvedColors = ResolvedColors {
            frame: 0xffffff,
            card: 0xffffff,
            panel: 0xf8f8f8,
            text: 0x343434,
            text_muted: 0x737373,
            border: 0xe5e5e5,
            border_strong: 0xd4d4d4,
            accent: 0x2563eb,
            selection: None,
            success: 0x16a34a,
            danger: 0xdc2626,
            warning: 0xd97706,
        };
        // Values sampled from the official Bruno dark theme: the main area is
        // #1E1E1E, chrome (title bar, sidebar, status bar) is #252525, and the
        // primary action blue is #307DC9.
        const DARK: ResolvedColors = ResolvedColors {
            frame: 0x1e1e1e,
            card: 0x252525,
            panel: 0x252525,
            text: 0xe8e8e8,
            text_muted: 0x9b9b9b,
            border: 0x333333,
            border_strong: 0x474747,
            accent: 0x307dc9,
            selection: Some(0x8a8a8f),
            success: 0x22c55e,
            danger: 0xef4444,
            warning: 0xf59e0b,
        };
        match id {
            BRUNO_LIGHT => Some(LIGHT),
            BRUNO_DARK => Some(DARK),
            _ => None,
        }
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

/// The default built-in id for an appearance.
pub fn default_id(dark: bool) -> &'static str {
    if dark {
        BRUNO_DARK
    } else {
        BRUNO_LIGHT
    }
}

/// The themes folder next to the settings file.
pub fn themes_dir() -> PathBuf {
    Settings::path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("themes")
}

/// All selectable themes for an appearance: built-ins first, then user files.
pub fn entries(set: &ThemeSet, dark: bool) -> Vec<ThemeEntry> {
    let mut list = vec![
        builtin_entry(BRUNO_LIGHT, dark),
        builtin_entry(BRUNO_DARK, dark),
    ];
    list.retain(|entry| entry.dark == dark);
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

fn builtin_dark(id: &str) -> Option<bool> {
    match id {
        BRUNO_LIGHT => Some(false),
        BRUNO_DARK => Some(true),
        _ => None,
    }
}

fn builtin_entry(id: &str, _dark: bool) -> ThemeEntry {
    ThemeEntry {
        id: id.to_string(),
        name: match id {
            BRUNO_LIGHT => "Bruno Light".to_string(),
            BRUNO_DARK => "Bruno Dark".to_string(),
            _ => id.to_string(),
        },
        dark: builtin_dark(id).unwrap_or(false),
        path: None,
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
        entries(self, dark)
            .into_iter()
            .find(|entry| entry.id == id)
            .unwrap_or_else(|| builtin_entry(default_id(dark), dark))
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
        if metadata.len() as usize > *budget {
            return Err(anyhow!("{} is too large", path.display()));
        }
        *budget -= metadata.len() as usize;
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
            "base": "bruno-dark",
            "colors": { "accent": "#e4ae49" }
        }"##;
        let clean = strip_json_comments(text);
        let file: ThemeFile = serde_json::from_str(&clean).expect("parses");
        assert_eq!(file.name.as_deref(), Some("kept // intact"));
        assert_eq!(file.base.as_deref(), Some("bruno-dark"));
    }

    #[test]
    fn resolves_overrides_on_top_of_base() {
        let file = ThemeFile {
            name: Some("Test".into()),
            base: Some(BRUNO_DARK.into()),
            dark: Some(true),
            colors: BTreeMap::from([("accent".to_string(), "#123456".to_string())]),
        };
        let colors = resolve_colors(&file, false);
        assert_eq!(colors.accent, 0x123456);
        assert_eq!(colors.frame, 0x1e1e1e);
        assert_eq!(colors.selection, Some(0x8a8a8f));
    }

    #[test]
    fn template_round_trips_to_the_same_colors() {
        let text = template("Round Trip", BRUNO_LIGHT);
        let file: ThemeFile = serde_json::from_str(&text).expect("template parses");
        let colors = resolve_colors(&file, false);
        let source = ResolvedColors::builtin(BRUNO_LIGHT).expect("exists");
        let template_colors = resolve_colors(
            &ThemeFile {
                base: Some(BRUNO_LIGHT.into()),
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
