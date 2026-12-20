//! `.env` file support for `{{process.env.NAME}}` interpolation.
//!
//! The official app lists the `.env*` files of a collection root in the
//! environments editor and feeds them to `process.env`. Here the files are
//! read when a collection opens and consulted by [`crate::vars`] before the
//! real process environment.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Parses the KEY=VALUE pairs of a `.env` file. `export` prefixes, whole-line
/// `#` comments, trailing comments on unquoted values and single-line single
/// or double quoted values are supported, as in the official dotenv reader.
/// Multi-line quoted values are not supported.
pub fn parse_dotenv(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    // A BOM would otherwise ride into the first key.
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some(split) = line.find(['=', ':']) else {
            continue;
        };
        let key = line[..split].trim();
        if key.is_empty() {
            continue;
        }
        let raw = line[split + 1..].trim();
        let value = match raw.chars().next() {
            Some(quote @ ('"' | '\'')) if raw.len() >= 2 => {
                let body = &raw[1..];
                match body.find(quote) {
                    Some(end) => body[..end].to_string(),
                    // Unterminated quote: keep the rest, newlines and all.
                    None => body.to_string(),
                }
            }
            _ => {
                // An unquoted value ends at a ` #` comment.
                let value = match raw.find(" #") {
                    Some(end) => raw[..end].trim_end(),
                    None => raw,
                };
                value.to_string()
            }
        };
        pairs.push((key.to_string(), value));
    }
    pairs
}

/// The `.env*` files of a collection root, in file-name order.
pub fn dotenv_file_list(root: &Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(".env"))
        })
        .collect();
    files.sort();
    files
}

/// Reads every `.env*` file of `root` in file-name order and merges their
/// pairs; later files win, so `.env.local` can override `.env`.
pub fn load_dotenv_files(root: &Path) -> HashMap<String, String> {
    let mut merged = HashMap::new();
    for file in dotenv_file_list(root) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for (key, value) in parse_dotenv(&text) {
            merged.insert(key, value);
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_pairs_and_comments() {
        let pairs = parse_dotenv(
            "# a comment\nPORT=3000\nexport TOKEN=abc\ngreeting: hello world\n",
        );
        assert_eq!(
            pairs,
            vec![
                ("PORT".to_string(), "3000".to_string()),
                ("TOKEN".to_string(), "abc".to_string()),
                ("greeting".to_string(), "hello world".to_string()),
            ]
        );
    }

    #[test]
    fn strips_the_bom_from_the_first_key() {
        let pairs = parse_dotenv("\u{FEFF}PORT=3000\n");
        assert_eq!(pairs, vec![("PORT".to_string(), "3000".to_string())]);
    }

    #[test]
    fn strips_quotes_and_trailing_comments() {
        let pairs = parse_dotenv(
            "A=\"two words\"\nB='single'\nC=tail # noted\nD=\"quoted # kept\"\nE='4.5'\n",
        );
        assert_eq!(pairs[0].1, "two words");
        assert_eq!(pairs[1].1, "single");
        assert_eq!(pairs[2].1, "tail");
        assert_eq!(pairs[3].1, "quoted # kept");
        assert_eq!(pairs[4].1, "4.5");
    }

    #[test]
    fn later_files_override_earlier_ones() {
        let dir = std::env::temp_dir().join("apicat-dotenv-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        std::fs::write(dir.join(".env"), "A=1\nB=2\n").expect("write .env");
        std::fs::write(dir.join(".env.local"), "B=3\nC=4\n").expect("write .env.local");
        let merged = load_dotenv_files(&dir);
        assert_eq!(merged.get("A").map(String::as_str), Some("1"));
        assert_eq!(merged.get("B").map(String::as_str), Some("3"));
        assert_eq!(merged.get("C").map(String::as_str), Some("4"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
