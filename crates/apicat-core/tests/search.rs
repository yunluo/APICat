//! Global search tests against a temporary collection.

use std::net::TcpListener;
use std::path::PathBuf;

use apicat_core::collection::load_collection;
use apicat_core::search::{search, SearchField};

fn temp_collection() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("apicat-search-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("environments")).unwrap();
    dir
}

#[test]
fn finds_requests_across_fields() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let _ = listener.local_addr().unwrap();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Search", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Get todo.bru"),
        "meta {\n  name: Get todo\n  type: http\n}\n\nget {\n  url: https://api.example.com/todos/1\n  body: none\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Create post.bru"),
        "meta {\n  name: Create post\n  type: http\n}\n\npost {\n  url: https://api.example.com/posts\n  body: json\n}\n\nheaders {\n  x-secret: token-abc123\n}\n\nbody:json {\n{\n  \"title\": \"webhook relay\"\n}\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Docs.bru"),
        "meta {\n  name: Docs request\n  type: http\n}\n\nget {\n  url: https://api.example.com/ping\n  body: none\n}\n\ndocs {\n# About the webhook service\n}\n",
    )
    .unwrap();

    let collection = load_collection(&dir).unwrap();

    let hits = search(&collection, "todos");
    assert_eq!(hits.len(), 1, "url hits: {hits:?}");
    assert_eq!(hits[0].field, SearchField::Url);
    assert_eq!(hits[0].name, "Get todo");

    let hits = search(&collection, "TOKEN-ABC123");
    assert_eq!(hits.len(), 1, "case-insensitive header hits: {hits:?}");
    assert_eq!(hits[0].field, SearchField::Header);

    let hits = search(&collection, "webhook");
    assert_eq!(hits.len(), 2, "body and docs hits: {hits:?}");
    assert!(hits.iter().any(|hit| hit.field == SearchField::Body));
    assert!(hits.iter().any(|hit| hit.field == SearchField::Docs));
    assert!(hits.iter().all(|hit| hit.snippet.contains("webhook")));

    // AND semantics: both terms must hit the same field of one request.
    let hits = search(&collection, "todos webhook");
    assert!(hits.is_empty(), "cross-field AND must not match: {hits:?}");

    assert!(search(&collection, "   ").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
