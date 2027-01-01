//! Consistency checks against the official Bruno v2 `.bru` fixtures.
//!
//! The fixtures live in the upstream repository; point OFFICIAL_BRUNO_HOME at
//! a checkout of usebruno/bruno (or keep the default Windows path used on this
//! machine) and the tests parse the same files the upstream grammar tests use.

use std::path::PathBuf;

use apicat_core::bru::{parse_request, write_request};

fn official_dir() -> Option<PathBuf> {
    let dir = std::env::var("OFFICIAL_BRUNO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            // Checkout layout used on this project: the Bruno reference is a
            // sibling of the APICat folder, on every OS.
            let sibling = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("..")
                .join("ref")
                .join("bruno");
            if sibling.is_dir() {
                sibling
            } else {
                PathBuf::from("D:\\Python_Work\\ref\\bruno")
            }
        });
    let dir = dir
        .join("packages")
        .join("bruno-lang")
        .join("v2")
        .join("tests");
    if dir.is_dir() {
        Some(dir)
    } else {
        None
    }
}

fn fixture(rel: &str) -> Option<String> {
    let path = official_dir()?.join(rel);
    std::fs::read_to_string(path).ok()
}

#[test]
fn parses_the_official_request_fixture() {
    let Some(text) = fixture("fixtures/request.bru") else {
        return;
    };
    let req = parse_request(&text);
    assert_eq!(req.name, "Send Bulk SMS");
    assert_eq!(req.method, "GET");
    assert_eq!(req.url, "https://api.textlocal.in/send/:id");
    assert_eq!(req.seq, Some(1));
    assert_eq!(req.tags, vec!["foo".to_string(), "bar".to_string()]);

    // query params: 9 rows, two disabled, exotic keys kept verbatim
    assert_eq!(req.query.len(), 8, "query rows: {:?}", req.query);
    assert_eq!(req.query[0].key, "apiKey");
    assert!(req.query.iter().any(|row| row.key == "key with spaces"));
    assert!(req.query.iter().any(|row| row.key == "{braces}"));
    assert!(req
        .query
        .iter()
        .any(|row| row.key == "disabled:colon:parameter" && !row.enabled));
    assert!(req
        .query
        .iter()
        .any(|row| row.key == "message" && !row.enabled));

    assert_eq!(req.path_params.len(), 1);
    assert_eq!(req.path_params[0].key, "id");

    assert_eq!(req.headers.len(), 8);
    assert!(req.headers.iter().any(|row| row.key == "colon:header"));
    assert!(req
        .headers
        .iter()
        .any(|row| row.key == "transaction-id" && !row.enabled));

    // The request activates bearer auth; every other auth block must survive.
    assert_eq!(req.auth_mode, AuthMode::Bearer);
    assert_eq!(req.auth_field("token"), "123");
    let extra_tokens: Vec<&str> = req
        .extra_auth
        .iter()
        .map(|(token, _)| token.as_str())
        .collect();
    assert_eq!(
        extra_tokens,
        vec!["awsv4", "basic", "wsse", "digest", "oauth2"],
        "inactive auth blocks must be preserved"
    );

    assert_eq!(req.body_kind, BodyKind::Json);
    assert!(req.body_text.contains("\"hello\": \"world\""));
    assert_eq!(req.body_form.len(), 0);

    // vars / asserts rows, including ~ and @ prefixes
    assert_eq!(req.vars_pre.len(), 2);
    assert!(req
        .vars_pre
        .iter()
        .any(|row| row.key == "returningDate" && !row.enabled));
    assert_eq!(req.vars_post.len(), 4);
    assert!(req
        .vars_post
        .iter()
        .any(|row| row.local && row.key == "orderNumber"));
    assert!(req
        .vars_post
        .iter()
        .any(|row| row.key == "petId" && !row.enabled));
    assert_eq!(req.asserts.len(), 2);
    assert!(req.asserts.iter().any(|row| !row.enabled));
    assert!(req.script_pre.contains("const foo = 'bar';"));
    assert!(req.tests.contains("expect(response.status).to.equal(200);"));
    assert!(req.docs.contains("auth token to be set"));

    // Round-trip: our writer output parses to the same request.
    let written = write_request(&req);
    let reparsed = parse_request(&written);
    assert_eq!(reparsed.auth_mode, req.auth_mode);
    assert_eq!(reparsed.extra_auth.len(), req.extra_auth.len());
    assert_eq!(reparsed.query.len(), req.query.len());
    assert_eq!(reparsed.headers.len(), req.headers.len());
}

#[test]
fn parses_the_official_settings_fixture() {
    let Some(text) = fixture("settings/fixtures/settings-all-options.bru") else {
        return;
    };
    let req = parse_request(&text);
    assert_eq!(req.timeout_ms, Some(60000));
    assert_eq!(req.follow_redirects, Some(false));
    assert_eq!(req.max_redirects, Some(0));
    assert_eq!(req.encode_url, Some(true));
    let reparsed = parse_request(&write_request(&req));
    assert_eq!(reparsed.max_redirects, Some(0));
}

#[test]
fn parses_the_official_custom_method_fixture() {
    let Some(text) = fixture("custom-methods/fixtures/custom-method.bru") else {
        return;
    };
    let req = parse_request(&text);
    assert_eq!(req.name, "Custom Method FETCH");
    assert_eq!(req.method, "FETCH");
    assert_eq!(req.url, "https://api.example.com/custom");
}

#[test]
fn parses_the_official_collection_fixture_defaults() {
    let Some(text) = fixture("fixtures/collection.bru") else {
        return;
    };
    let defaults = apicat_core::bru::parse_defaults(&text);
    // auth { mode: none } selects no auth even though other blocks exist
    assert_eq!(defaults.auth_mode, AuthMode::None);
    assert_eq!(defaults.headers.len(), 3);
    assert!(defaults
        .headers
        .iter()
        .any(|row| row.key == "transaction-id" && !row.enabled));
    assert_eq!(defaults.vars_pre.len(), 2);
}

use apicat_core::model::{AuthMode, BodyKind};
