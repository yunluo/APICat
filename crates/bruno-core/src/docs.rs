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

/// Renders the collection as one self-contained HTML documentation page:
/// a filterable request index on the left, request sections with method, URL
/// and docs on the right. No external assets or network access are needed.
pub fn collection_html(collection: &Collection) -> String {
    let name = escape_html(collection.name().trim());
    let name = if name.is_empty() {
        "Collection".to_string()
    } else {
        name
    };
    let mut nav = String::new();
    let mut sections = String::new();
    let mut index = 0usize;
    let mut requests = 0usize;
    let mut folders = 0usize;
    let mut folder_ids: Vec<String> = Vec::new();
    let collection_docs = collection.defaults.docs.trim();
    if !collection_docs.is_empty() {
        sections.push_str(&format!(
            "<section class=\"collection-docs\">{}</section>",
            docs_block(collection_docs)
        ));
    }
    for item in &collection.items {
        write_html_item(
            item,
            &mut nav,
            &mut sections,
            &mut index,
            &mut requests,
            &mut folders,
            &mut folder_ids,
        );
    }
    let generated = chrono::Local::now().format("%Y-%m-%d %H:%M");
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{name} — API documentation</title>
<style>
:root{{--bg:#ffffff;--fg:#1f2328;--muted:#656d76;--border:#d0d7de;--code:#f6f8fa;--link:#0969da}}
@media (prefers-color-scheme: dark){{:root{{--bg:#0d1117;--fg:#e6edf3;--muted:#8b949e;--border:#30363d;--code:#161b22;--link:#58a6ff}}}}
*{{box-sizing:border-box}}
body{{margin:0;display:flex;background:var(--bg);color:var(--fg);font-family:-apple-system,"Segoe UI",Roboto,"Helvetica Neue",Arial,sans-serif;line-height:1.55}}
aside{{position:sticky;top:0;width:300px;height:100vh;overflow:auto;padding:20px;border-right:1px solid var(--border);flex-shrink:0}}
aside h1{{font-size:18px;margin:0 0 4px}}
.meta{{color:var(--muted);font-size:12px;margin:0 0 16px}}
#filter{{width:100%;padding:7px 10px;border:1px solid var(--border);border-radius:6px;background:var(--bg);color:var(--fg);font-size:13px;margin-bottom:14px}}
nav ul{{list-style:none;margin:0;padding:0}}
nav li{{margin:2px 0}}
nav a{{display:block;padding:5px 8px;border-radius:5px;color:var(--fg);text-decoration:none;font-size:13px}}
nav a:hover{{background:var(--code)}}
nav .folder-link{{font-weight:600}}
main{{flex:1;min-width:0;max-width:980px;padding:32px 44px 80px}}
main h1{{font-size:28px;margin:0 0 6px}}
section.collection-docs{{margin:20px 0 8px}}
h2.folder{{font-size:20px;margin:36px 0 8px;padding-bottom:6px;border-bottom:1px solid var(--border)}}
article.request{{padding:22px 0;border-bottom:1px solid var(--border)}}
article.request h3{{font-size:16px;margin:0 0 8px;display:flex;align-items:center;gap:8px}}
.method{{font:600 11px ui-monospace,SFMono-Regular,Consolas,monospace;padding:2px 7px;border-radius:4px;color:#fff;background:#6e7781;letter-spacing:.4px}}
.method.get{{background:#1a7f37}}.method.post{{background:#0969da}}.method.put{{background:#9a6700}}.method.patch{{background:#8250df}}.method.delete{{background:#cf222e}}.method.head{{background:#57606a}}.method.options{{background:#6639ba}}.method.trace{{background:#57606a}}
.url{{margin:0 0 10px;color:var(--muted);font:12px ui-monospace,SFMono-Regular,Consolas,monospace;word-break:break-all}}
pre.docs{{white-space:pre-wrap;word-break:break-word;background:var(--code);padding:12px 14px;border-radius:6px;font:13px/1.5 ui-monospace,SFMono-Regular,Consolas,monospace;margin:0}}
footer{{margin-top:48px;color:var(--muted);font-size:12px}}
@media (max-width:760px){{body{{display:block}}aside{{position:static;width:auto;height:auto;border-right:0;border-bottom:1px solid var(--border)}}main{{padding:24px 20px}}}}
</style>
</head>
<body>
<aside>
<h1>{name}</h1>
<p class="meta">{requests} requests · {folders} folders<br>Generated by APICat {version} · {generated}</p>
<input id="filter" type="search" placeholder="Filter requests" aria-label="Filter requests">
<nav><ul>{nav}</ul></nav>
</aside>
<main>
<h1>{name}</h1>
{sections}
<footer>Generated with APICat {version} on {generated}.</footer>
</main>
<script>
(function(){{
  var input = document.getElementById('filter');
  if (!input) return;
  var articles = Array.prototype.slice.call(document.querySelectorAll('article.request'));
  var folders = Array.prototype.slice.call(document.querySelectorAll('h2.folder'));
  var links = Array.prototype.slice.call(document.querySelectorAll('nav a'));
  input.addEventListener('input', function() {{
    var query = input.value.trim().toLowerCase();
    var matching = {{}};
    folders.forEach(function(folder) {{
      if (query !== '' && folder.textContent.toLowerCase().indexOf(query) !== -1) {{
        matching[folder.getAttribute('data-folder')] = true;
      }}
    }});
    articles.forEach(function(article) {{
      var hit = query === '' || article.textContent.toLowerCase().indexOf(query) !== -1;
      if (!hit) {{
        var chain = (article.getAttribute('data-folders') || '').split(' ');
        hit = chain.some(function(id) {{ return matching[id]; }});
      }}
      article.hidden = !hit;
    }});
    folders.forEach(function(folder) {{
      var id = folder.getAttribute('data-folder');
      var has = articles.some(function(article) {{
        if (article.hidden) return false;
        var chain = ' ' + (article.getAttribute('data-folders') || '') + ' ';
        return chain.indexOf(' ' + id + ' ') !== -1;
      }});
      folder.hidden = !(has || matching[id]);
    }});
    links.forEach(function(link) {{
      var target = document.querySelector(link.getAttribute('href'));
      link.hidden = target ? target.hidden : false;
    }});
  }});
}})();
</script>
</body>
</html>
"#,
        version = env!("CARGO_PKG_VERSION"),
    )
}

fn write_html_item(
    item: &Item,
    nav: &mut String,
    sections: &mut String,
    index: &mut usize,
    requests: &mut usize,
    folders: &mut usize,
    folder_ids: &mut Vec<String>,
) {
    if item.name.starts_with('.') {
        return;
    }
    if item.kind == crate::model::ItemKind::Folder {
        *index += 1;
        *folders += 1;
        let id = format!("folder-{}", *index);
        let name = escape_html(item.name.trim());
        nav.push_str(&format!(
            "<li><a class=\"folder-link\" href=\"#{id}\">{name}</a></li>"
        ));
        folder_ids.push(id.clone());
        let docs = item.defaults.docs.trim();
        sections.push_str(&format!(
            "<h2 class=\"folder\" data-folder=\"{id}\" id=\"{id}\">{name}</h2>{}",
            if docs.is_empty() {
                String::new()
            } else {
                docs_block(docs)
            }
        ));
        for child in &item.children {
            write_html_item(child, nav, sections, index, requests, folders, folder_ids);
        }
        folder_ids.pop();
        return;
    }
    let Some(request) = &item.request else {
        return;
    };
    *index += 1;
    *requests += 1;
    let id = format!("request-{}", *index);
    let title = if item.name.trim().is_empty() {
        request.name.trim()
    } else {
        item.name.trim()
    };
    let title = escape_html(title);
    let method = request.method.trim().to_uppercase();
    let method_class = escape_html(&method.to_ascii_lowercase());
    let method = escape_html(&method);
    let url = escape_html(request.url.trim());
    nav.push_str(&format!(
        "<li><a href=\"#{id}\"><span class=\"method {method_class}\">{method}</span> {title}</a></li>"
    ));
    let mut section = format!(
        "<article class=\"request\" id=\"{id}\" data-folders=\"{}\"><h3><span class=\"method {method_class}\">{method}</span> {title}</h3>",
        folder_ids.join(" ")
    );
    if !url.is_empty() {
        section.push_str(&format!(
            "<p class=\"url\">{method} {url}</p>"
        ));
    }
    let docs = request.docs.trim();
    if !docs.is_empty() {
        section.push_str(&docs_block(docs));
    }
    section.push_str("</article>");
    sections.push_str(&section);
}

fn docs_block(text: &str) -> String {
    format!("<pre class=\"docs\">{}</pre>", escape_html(text))
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(character),
        }
    }
    out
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

    #[test]
    fn exports_a_standalone_html_page() {
        let mut request = Request::new("List <todos>", "GET");
        request.url = "{{host}}/todos?a=1&b=<2>".to_string();
        request.docs = "Returns <b>every</b> todo & more.".to_string();
        let items = vec![Item {
            name: "List <todos>".to_string(),
            seq: Some(1),
            path: "List todos.yml".into(),
            kind: ItemKind::Request,
            defaults: RequestDefaults::default(),
            request: Some(request),
            children: Vec::new(),
        }];
        let html = collection_html(&collection(items, "The <todo> service."));
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<title>Todo API — API documentation</title>"));
        assert!(html.contains("1 requests · 0 folders"));
        assert!(html.contains("The &lt;todo&gt; service."));
        assert!(html.contains("Returns &lt;b&gt;every&lt;/b&gt; todo &amp; more."));
        assert!(html.contains("{{host}}/todos?a=1&amp;b=&lt;2&gt;"));
        assert!(html.contains("id=\"request-1\""));
        assert!(html.contains("class=\"method get\""));
        assert!(!html.contains("cdn."));
    }

    #[test]
    fn html_associates_requests_with_their_folders() {
        let request = Request::new("Inside", "GET");
        let items = vec![Item {
            name: "Group".to_string(),
            seq: Some(1),
            path: "Group".into(),
            kind: ItemKind::Folder,
            defaults: RequestDefaults::default(),
            request: None,
            children: vec![Item {
                name: "Inside".to_string(),
                seq: Some(1),
                path: "Group/Inside.yml".into(),
                kind: ItemKind::Request,
                defaults: RequestDefaults::default(),
                request: Some(request),
                children: Vec::new(),
            }],
        }];
        let html = collection_html(&collection(items, ""));
        assert!(html.contains("data-folder=\"folder-1\""));
        assert!(html.contains("data-folders=\"folder-1\""));
        assert!(html.contains("matching[folder.getAttribute('data-folder')]"));
    }
}
