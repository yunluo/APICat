//! End-to-end runner test with a local HTTP server, no external network required.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread;

use bruno_core::runner::{run_path, RunOptions};

fn temp_collection() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bruno-runner-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("environments")).unwrap();
    dir
}

#[test]
fn runs_request_with_vars_headers_asserts_and_tests() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Test Collection", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("collection.bru"),
        "meta {\n  name: Test Collection\n  type: collection\n}\n\nheaders {\n  x-collection: yes\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("environments").join("Local.bru"),
        format!("vars {{\n  base: http://127.0.0.1:{port}\n  greeting: hello\n}}\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("Hello.bru"),
        r#"meta {
  name: Hello
  type: http
  seq: 1
}

get {
  url: {{base}}/hello
  body: none
  auth: none
}

params:query {
  q: 42
}

headers {
  x-request: yes
}

assert {
  res.status: eq 200
  res.body.message: eq sup
}

tests {
  test("greeting", function() {
    expect(res.getBody().message).to.equal("sup");
  });
}
"#,
    )
    .unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let read = stream.read(&mut buffer).unwrap();
        let text = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
        assert!(
            text.starts_with("get /hello?q=42 "),
            "unexpected request: {text}"
        );
        assert!(
            text.contains("x-collection: yes"),
            "missing inherited header: {text}"
        );
        assert!(
            text.contains("x-request: yes"),
            "missing request header: {text}"
        );
        let body = r#"{"message":"sup","items":[1,2,3]}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });

    let summary = run_path(
        &dir,
        &RunOptions {
            environment: Some("Local".to_string()),
            recursive: true,
            ..RunOptions::default()
        },
    )
    .unwrap();
    server.join().unwrap();

    assert_eq!(summary.runs.len(), 1, "expected exactly one request");
    let run = &summary.runs[0];
    assert!(run.success, "run failed: {:?} {:?}", run.error, run.logs);
    assert_eq!(run.status, Some(200));
    assert_eq!(run.assertions.len(), 2);
    assert!(run.assertions.iter().all(|assertion| assertion.passed));
    assert_eq!(run.tests.len(), 1);
    assert!(run.tests[0].passed);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reports_failed_assertions() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Failures", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Fail.bru"),
        format!(
            "meta {{\n  name: Fail\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/fail\n  body: none\n  auth: none\n}}\n\nassert {{\n  res.status: eq 201\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 4096];
        let _ = stream.read(&mut buffer);
        write!(
            stream,
            "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope"
        )
        .unwrap();
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    server.join().unwrap();
    assert!(!summary.success());
    assert_eq!(summary.failed(), 1);
    assert_eq!(summary.runs[0].assertion_failures(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
