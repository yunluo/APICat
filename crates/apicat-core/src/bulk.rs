//! The bulk editor format: one key/value pair per line.
//!
//! The official app lets a request's query parameters and headers be edited as
//! plain text. Each line holds a `name:value` pair; a line that starts with
//! `//` is a disabled pair, the same way the table shows it.

use crate::model::KeyValue;

/// Renders rows as the bulk editor text: one `name:value` pair per line, with
/// disabled rows commented out.
pub fn serialize(rows: &[KeyValue]) -> String {
    rows.iter()
        .map(|row| {
            let prefix = if row.enabled { "" } else { "//" };
            format!("{prefix}{}:{}", row.key, row.value)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parses the bulk editor text back into rows.
///
/// The description and the other fields the bulk editor does not show are kept
/// from the row they came from: rows are matched by name, and the closest row
/// with that name wins, so a duplicated name keeps its own metadata.
pub fn parse(text: &str, original: &[KeyValue]) -> Vec<KeyValue> {
    let mut candidates: Vec<(String, Option<KeyValue>, bool)> = original
        .iter()
        .map(|row| (row.key.clone(), Some(row.clone()), false))
        .collect();

    let mut rows = Vec::new();
    for line in text.split('\n') {
        let enabled = !line.trim_start().starts_with("//");
        let pair = line.trim_start().trim_start_matches("//");
        let Some(separator) = pair.find(':') else {
            continue;
        };
        let key = pair[..separator].trim().to_string();
        let value = pair[separator + 1..].trim().to_string();

        // The closest untouched row with the same name keeps its metadata.
        let mut best: Option<usize> = None;
        let mut best_distance = usize::MAX;
        for (index, (name, _, taken)) in candidates.iter().enumerate() {
            if *taken || *name != key {
                continue;
            }
            let distance = index.abs_diff(rows.len());
            if distance < best_distance {
                best_distance = distance;
                best = Some(index);
            }
        }
        let mut row = KeyValue::new(key, value);
        row.enabled = enabled;
        if let Some(index) = best {
            candidates[index].2 = true;
            if let Some(source) = candidates[index].1.clone() {
                row.description = source.description;
                row.local = source.local;
                row.kind = source.kind;
                row.content_type = source.content_type;
            }
        }
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_enabled_and_disabled_rows() {
        let rows = vec![
            KeyValue::new("name", "Bot"),
            {
                let mut row = KeyValue::new("page", "2");
                row.enabled = false;
                row
            },
        ];
        assert_eq!(serialize(&rows), "name:Bot\n//page:2");
    }

    #[test]
    fn parses_pairs_and_keeps_disabled_rows_disabled() {
        let rows = parse("name:Bot\n//page:2\n", &[]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].key, "name");
        assert_eq!(rows[0].value, "Bot");
        assert!(rows[0].enabled);
        assert_eq!(rows[1].key, "page");
        assert!(!rows[1].enabled);
    }

    #[test]
    fn keeps_the_description_of_matching_rows() {
        let mut original = KeyValue::new("name", "Bot");
        original.description = Some("the name".to_string());
        let rows = parse("name:Apicat\n", &[original]);
        assert_eq!(rows[0].value, "Apicat");
        assert_eq!(rows[0].description.as_deref(), Some("the name"));
    }

    #[test]
    fn a_new_name_has_no_description() {
        let mut original = KeyValue::new("name", "Bot");
        original.description = Some("the name".to_string());
        let rows = parse("other:1\n", &[original]);
        assert_eq!(rows[0].description, None);
    }
}
