//! Markdown documentation exported from a collection.
//!
//! The export follows the tree: the collection is the top heading, folders
//! nest below it and each request contributes its method, URL and Markdown
//! docs. Requests and folders without docs still get a heading, so the file
//! doubles as a compact API reference.

use crate::model::{Collection, Item};

/// Renders the collection's docs as one Markdown document.
pub fn collection_markdown(collection: &Collection) -> String {
    let name = collection.name().trim();
    let mut sections = Vec::new();
    let mut title = format!("# {}", if name.is_empty() { "Collection" } else { name });
    let docs = collection.defaults.docs.trim();
    if !docs.is_empty() {
        title.push_str("\n\n");
        title.push_str(docs);
    }
    sections.push(title);
    for item in &collection.items {
        write_item(item, 2, &mut sections);
    }
    format!("{}\n", sections.join("\n\n"))
}

fn write_item(item: &Item, level: usize, sections: &mut Vec<String>) {
    // Housekeeping folders such as `.bruno` are not part of the API docs.
    if item.name.starts_with('.') {
        return;
    }
    let heading = "#".repeat(level.min(6));
    if item.kind == crate::model::ItemKind::Folder {
        let mut section = format!("{heading} {}", item.name);
        let docs = item.defaults.docs.trim();
        if !docs.is_empty() {
            section.push_str("\n\n");
            section.push_str(docs);
        }
        sections.push(section);
        for child in &item.children {
            write_item(child, level + 1, sections);
        }
        return;
    }
    let Some(request) = &item.request else {
        return;
    };
    let title = if item.name.trim().is_empty() {
        request.name.trim()
    } else {
        item.name.trim()
    };
    let mut section = format!("{heading} {}", title);
    let url = request.url.trim();
    if !url.is_empty() {
        section.push_str(&format!("\n\n`{}` `{}`", request.method, url));
    }
    let docs = request.docs.trim();
    if !docs.is_empty() {
        section.push_str("\n\n");
        section.push_str(docs);
    }
    sections.push(section);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Collection, CollectionConfig, Item, ItemKind, Request, RequestDefaults,
    };

    fn collection(items: Vec<Item>, docs: &str) -> Collection {
        Collection {
            root: std::path::PathBuf::from("."),
            config: CollectionConfig {
                name: "Todo API".to_string(),
                ..CollectionConfig::default()
            },
            defaults: RequestDefaults {
                docs: docs.to_string(),
                ..RequestDefaults::default()
            },
            items,
            environments: Vec::new(),
        }
    }

    #[test]
    fn exports_collection_folders_and_request_docs() {
        let mut request = Request::new("List todos", "GET");
        request.url = "{{host}}/todos".to_string();
        request.docs = "Returns every todo.".to_string();
        let mut nested = Request::new("Create todo", "POST");
        nested.url = "{{host}}/todos".to_string();
        nested.docs = "Creates one todo.".to_string();
        let items = vec![
            Item {
                name: "Todos".to_string(),
                seq: Some(1),
                path: "Todos".into(),
                kind: ItemKind::Folder,
                defaults: RequestDefaults {
                    docs: "Everything about todos.".to_string(),
                    ..RequestDefaults::default()
                },
                request: None,
                children: vec![Item {
                    name: "Create todo".to_string(),
                    seq: Some(1),
                    path: "Todos/Create todo.yml".into(),
                    kind: ItemKind::Request,
                    defaults: RequestDefaults::default(),
                    request: Some(nested),
                    children: Vec::new(),
                }],
            },
            Item {
                name: "List todos".to_string(),
                seq: Some(2),
                path: "List todos.yml".into(),
                kind: ItemKind::Request,
                defaults: RequestDefaults::default(),
                request: Some(request),
                children: Vec::new(),
            },
        ];
        let markdown = collection_markdown(&collection(items, "The todo service."));
        assert!(markdown.starts_with("# Todo API\n\nThe todo service."));
        assert!(markdown.contains("## Todos\n\nEverything about todos."));
        assert!(markdown.contains("### Create todo\n\n`POST` `{{host}}/todos`\n\nCreates one todo."));
        assert!(markdown.contains("## List todos\n\n`GET` `{{host}}/todos`\n\nReturns every todo."));
        assert!(markdown.ends_with('\n'));
    }

    #[test]
    fn keeps_headings_for_items_without_docs() {
        let request = Request::new("Ping", "GET");
        let items = vec![Item {
            name: "Ping".to_string(),
            seq: Some(1),
            path: "Ping.bru".into(),
            kind: ItemKind::Request,
            defaults: RequestDefaults::default(),
            request: Some(request),
            children: Vec::new(),
        }];
        let markdown = collection_markdown(&collection(items, ""));
        assert_eq!(markdown, "# Todo API\n\n## Ping\n");
    }
}
