//! End-to-end runner test with a local HTTP server, no external network required.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use apicat_core::runner::{run_path, RunOptions};
use base64::Engine as _;

fn temp_collection() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("apicat-runner-test-{}", uuid::Uuid::new_v4()));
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
  url: {{base}}/hello?q=42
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

#[test]
fn retries_digest_auth_after_a_401_challenge() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Digest", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Digest.bru"),
        format!(
            "meta {{\n  name: Digest\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/protected\n  body: none\n  auth: digest\n}}\n\nauth:digest {{\n  username: Mufasa\n  password: secret\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        // First request: no credentials, answer with a challenge.
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let read = stream.read(&mut buffer).unwrap();
        let first = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
        assert!(
            !first.contains("authorization:"),
            "first request should be unauthenticated: {first}"
        );
        write!(
            stream,
            "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"apicat\", nonce=\"abcdef\", qop=\"auth\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        drop(stream);

        // Second request: the runner retries with a computed digest header.
        let (mut stream, _) = listener.accept().unwrap();
        let read = stream.read(&mut buffer).unwrap();
        let second = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
        assert!(
            second.contains("authorization: digest username=\"mufasa\""),
            "missing digest header: {second}"
        );
        assert!(
            second.contains("realm=\"apicat\""),
            "missing realm: {second}"
        );
        assert!(second.contains("response=\""), "missing response: {second}");
        let body = r#"{"ok":true}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    server.join().unwrap();
    assert_eq!(summary.runs.len(), 1);
    let run = &summary.runs[0];
    assert!(run.success, "run failed: {:?}", run.error);
    assert_eq!(run.status, Some(200));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fetches_an_oauth2_token_and_sends_the_bearer_header() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "OAuth2", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("OAuth.bru"),
        format!(
            "meta {{\n  name: OAuth\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/resource\n  body: none\n  auth: oauth2\n}}\n\nauth:oauth2 {{\n  grant_type: client_credentials\n  access_token_url: http://127.0.0.1:{port}/token\n  client_id: cid\n  client_secret: csecret\n  scope: read\n  token_header_prefix: Bearer\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        // Token endpoint.
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let read = stream.read(&mut buffer).unwrap();
        let token_request = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
        assert!(
            token_request.starts_with("post /token "),
            "unexpected token request: {token_request}"
        );
        assert!(
            token_request.contains("grant_type=client_credentials"),
            "missing grant: {token_request}"
        );
        assert!(
            token_request.contains("client_id=cid"),
            "missing client id: {token_request}"
        );
        let body = r#"{"access_token":"tok-123","token_type":"Bearer","expires_in":3600}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
        drop(stream);

        // Protected resource.
        let (mut stream, _) = listener.accept().unwrap();
        let read = stream.read(&mut buffer).unwrap();
        let resource = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
        assert!(
            resource.starts_with("get /resource "),
            "unexpected resource request: {resource}"
        );
        assert!(
            resource.contains("authorization: bearer tok-123"),
            "missing bearer token: {resource}"
        );
        let body = r#"{"ok":true}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    server.join().unwrap();
    assert_eq!(summary.runs.len(), 1);
    let run = &summary.runs[0];
    assert!(run.success, "run failed: {:?}", run.error);
    assert_eq!(run.status, Some(200));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn completes_the_ntlm_handshake() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "NTLM", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Ntlm.bru"),
        format!(
            "meta {{\n  name: Ntlm\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/secure\n  body: none\n  auth: ntlm\n}}\n\nauth:ntlm {{\n  username: alice\n  password: secret\n  domain: DOMAIN\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        // 1. Unauthenticated request -> offer NTLM.
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let read = stream.read(&mut buffer).unwrap();
        let first = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
        assert!(
            !first.contains("authorization:"),
            "unexpected auth: {first}"
        );
        write!(
            stream,
            "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: NTLM\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        drop(stream);

        // 2. Type 1 negotiate -> answer with a Type 2 challenge.
        let mut challenge = Vec::new();
        challenge.extend(b"NTLMSSP\0");
        challenge.extend(2u32.to_le_bytes());
        challenge.extend([0u8; 8]);
        challenge.extend(1u32.to_le_bytes());
        challenge.extend([9u8, 8, 7, 6, 5, 4, 3, 2]);
        challenge.extend([0u8; 8]);
        challenge.extend([0u8; 8]);
        let challenge = base64::engine::general_purpose::STANDARD.encode(&challenge);

        let (mut stream, _) = listener.accept().unwrap();
        let read = stream.read(&mut buffer).unwrap();
        let second = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
        assert!(
            second.contains("authorization: ntlm tlrmtvnt"),
            "missing negotiate message: {second}"
        );
        write!(
            stream,
            "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: NTLM {challenge}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        drop(stream);

        // 3. Type 3 authenticate -> accept.
        let (mut stream, _) = listener.accept().unwrap();
        let read = stream.read(&mut buffer).unwrap();
        let third = String::from_utf8_lossy(&buffer[..read]).to_string();
        assert!(
            third
                .to_lowercase()
                .contains("authorization: ntlm tlrmtvnt"),
            "missing authenticate message: {third}"
        );
        let token = third
            .lines()
            .find(|line| {
                line.to_ascii_lowercase()
                    .starts_with("authorization: ntlm ")
            })
            .and_then(|line| line.split_whitespace().nth(2))
            .expect("type 3 token");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(token)
            .expect("type 3 base64");
        assert_eq!(&bytes[..8], b"NTLMSSP\0");
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 3);
        let body = r#"{"ok":true}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    server.join().unwrap();
    assert_eq!(summary.runs.len(), 1);
    let run = &summary.runs[0];
    assert!(run.success, "run failed: {:?}", run.error);
    assert_eq!(run.status, Some(200));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn signs_oauth1_requests_with_a_header() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "OAuth1", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("OAuth1.bru"),
        format!(
            "meta {{\n  name: OAuth1\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/hello\n  body: none\n  auth: oauth1\n}}\n\nauth:oauth1 {{\n  consumerKey: ck\n  consumerSecret: cs\n  accessToken: at\n  accessTokenSecret: ats\n  signatureMethod: HMAC-SHA1\n  placement: header\n  nonce: fixed-nonce\n  timestamp: 1700000000\n  version: 1.0\n  realm: test\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let read = stream.read(&mut buffer).unwrap();
        let request = String::from_utf8_lossy(&buffer[..read]).to_string();
        let lower = request.to_lowercase();
        assert!(
            lower.contains("authorization: oauth realm=\"test\""),
            "missing oauth header: {request}"
        );
        assert!(
            lower.contains("oauth_consumer_key=\"ck\""),
            "missing consumer key: {request}"
        );
        assert!(
            lower.contains("oauth_token=\"at\""),
            "missing token: {request}"
        );
        assert!(
            lower.contains("oauth_timestamp=\"1700000000\""),
            "missing timestamp: {request}"
        );
        assert!(
            lower.contains("oauth_nonce=\"fixed-nonce\""),
            "missing nonce: {request}"
        );
        assert!(
            lower.contains("oauth_signature=\""),
            "missing signature: {request}"
        );
        let body = r#"{"ok":true}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    server.join().unwrap();
    assert_eq!(summary.runs.len(), 1);
    let run = &summary.runs[0];
    assert!(run.success, "run failed: {:?}", run.error);
    assert_eq!(run.status, Some(200));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn routes_requests_through_a_collection_proxy() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        format!(
            r#"{{ "version": "1", "name": "Proxy", "type": "collection", "proxy": {{ "enabled": true, "protocol": "http", "hostname": "127.0.0.1", "port": {port}, "auth": {{ "enabled": false }}, "bypassProxy": "" }} }}"#
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("Proxied.bru"),
        "meta {\n  name: Proxied\n  type: http\n  seq: 1\n}\n\nget {\n  url: http://proxy-target.invalid/hello\n  body: none\n  auth: none\n}\n",
    )
    .unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let read = stream.read(&mut buffer).unwrap();
        let request = String::from_utf8_lossy(&buffer[..read]).to_string();
        assert!(
            request.starts_with("GET http://proxy-target.invalid/hello "),
            "request was not proxied: {request}"
        );
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
        )
        .unwrap();
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    server.join().unwrap();
    assert_eq!(summary.runs.len(), 1);
    assert!(summary.runs[0].success, "{:?}", summary.runs[0].error);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keeps_cookies_between_requests() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Cookies", "type": "collection" }"#,
    )
    .unwrap();
    for (seq, name) in [(1, "First"), (2, "Second")] {
        std::fs::write(
            dir.join(format!("{name}.bru")),
            format!(
                "meta {{\n  name: {name}\n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/{}\n  body: none\n  auth: none\n}}\n",
                name.to_lowercase()
            ),
        )
        .unwrap();
    }

    let server = thread::spawn(move || {
        let mut buffer = [0u8; 8192];
        let (mut first, _) = listener.accept().unwrap();
        let read = first.read(&mut buffer).unwrap();
        assert!(!String::from_utf8_lossy(&buffer[..read])
            .to_lowercase()
            .contains("cookie:"));
        write!(
            first,
            "HTTP/1.1 200 OK\r\nSet-Cookie: sid=abc123; Path=/\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
        )
        .unwrap();
        drop(first);

        let (mut second, _) = listener.accept().unwrap();
        let read = second.read(&mut buffer).unwrap();
        let request = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
        assert!(
            request.contains("cookie: sid=abc123"),
            "cookie was not replayed: {request}"
        );
        write!(
            second,
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
        )
        .unwrap();
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    server.join().unwrap();
    assert_eq!(summary.runs.len(), 2);
    for run in &summary.runs {
        assert!(run.success, "run failed: {:?}", run.error);
    }
    let stored = apicat_core::cookies::list(&dir);
    assert!(
        stored
            .iter()
            .any(|cookie| cookie.name == "sid" && cookie.value == "abc123"),
        "cookie jar was not persisted: {stored:?}"
    );
    assert!(dir.join(".bruno").join("cookies.json").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn post_response_scripts_see_cookies_stored_by_the_response() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Cookies", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Login.bru"),
        format!(
            "meta {{\n  name: Login\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/login\n  body: none\n  auth: none\n}}\n\nscript:post-response {{\n  test(\"sees stored cookie\", function() {{\n    expect(bru.cookies.get(\"sid\")).to.equal(\"abc123\");\n  }});\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let _ = stream.read(&mut buffer).unwrap();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nSet-Cookie: sid=abc123; Path=/\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
        )
        .unwrap();
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    server.join().unwrap();
    assert_eq!(summary.runs.len(), 1);
    let run = &summary.runs[0];
    assert!(run.success, "run failed: {:?} {:?}", run.error, run.logs);
    assert_eq!(run.tests.len(), 1);
    assert!(run.tests[0].passed, "{:?}", run.tests[0].error);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pre_request_script_can_await_a_request_of_its_own() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Scripted", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Main.bru"),
        format!(
            "meta {{\n  name: Main\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/main\n  body: none\n  auth: none\n}}\n\nheaders {{\n  x-token: {{{{token}}}}\n}}\n\nscript:pre-request {{\n  const login = await bru.sendRequest({{ method: \"POST\", url: \"http://127.0.0.1:{port}/login\", data: {{ user: \"me\" }} }});\n  bru.setEnvVar(\"token\", login.data.token);\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        let mut seen = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 8192];
            let read = stream.read(&mut buffer).unwrap();
            let text = String::from_utf8_lossy(&buffer[..read]).to_string();
            let body = if text.starts_with("POST /login") {
                r#"{"token":"t-123"}"#
            } else {
                r#"{"ok":true}"#
            };
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
            seen.push(text);
        }
        seen
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    let seen = server.join().unwrap();
    assert_eq!(summary.runs.len(), 1);
    assert!(
        summary.runs[0].success,
        "run failed: {:?}",
        summary.runs[0].error
    );
    assert!(seen[0].starts_with("POST /login "), "{}", seen[0]);
    assert!(seen[0].contains(r#"{"user":"me"}"#), "{}", seen[0]);
    assert!(seen[1].starts_with("GET /main "), "{}", seen[1]);
    assert!(
        seen[1].to_ascii_lowercase().contains("x-token: t-123"),
        "the variable the scripted request set is interpolated: {}",
        seen[1]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn streams_server_sent_events() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "SSE", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Stream.bru"),
        format!(
            "meta {{\n  name: Stream\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/events\n  body: none\n  auth: none\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let _ = stream.read(&mut buffer).unwrap();
        let payload = "data: first\n\ndata: second\n\n";
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        )
        .unwrap();
    });

    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink_target = seen.clone();
    let options = RunOptions {
        on_event: Some(Arc::new(move |event| {
            sink_target.lock().unwrap().push(event);
        })),
        ..RunOptions::default()
    };
    let summary = run_path(&dir, &options).unwrap();
    server.join().unwrap();

    assert_eq!(summary.runs.len(), 1);
    let run = &summary.runs[0];
    assert!(run.success, "run failed: {:?}", run.error);
    assert_eq!(run.events.len(), 2);
    assert_eq!(run.events[0].data, "first");
    assert_eq!(run.events[1].data, "second");
    let streamed = seen.lock().unwrap();
    assert_eq!(streamed.len(), 2);
    assert_eq!(streamed[1].data, "second");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn streams_the_response_body_while_it_downloads() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Body", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Download.bru"),
        format!(
            "meta {{\n  name: Download\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/large\n  body: none\n  auth: none\n}}\n"
        ),
    )
    .unwrap();

    let first = "a".repeat(9_000);
    let second = "tail".to_string();
    let sent_first = first.clone();
    let sent_second = second.clone();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let _ = stream.read(&mut buffer).unwrap();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            sent_first.len() + sent_second.len()
        )
        .unwrap();
        // The first chunk alone fills the dispatch threshold, so it reaches
        // the sink before the rest of the body exists.
        write!(stream, "{sent_first}").unwrap();
        stream.flush().unwrap();
        thread::sleep(std::time::Duration::from_millis(200));
        write!(stream, "{sent_second}").unwrap();
        stream.flush().unwrap();
    });

    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink_target = Arc::clone(&seen);
    let options = RunOptions {
        on_body: Some(Arc::new(move |text| {
            sink_target.lock().unwrap().push(text.to_string());
        })),
        ..RunOptions::default()
    };
    let summary = run_path(&dir, &options).unwrap();
    server.join().unwrap();

    assert_eq!(summary.runs.len(), 1);
    let run = &summary.runs[0];
    assert!(run.success, "run failed: {:?}", run.error);
    let streamed = seen.lock().unwrap();
    assert!(
        streamed.len() >= 2,
        "the body should arrive in pieces, got {}",
        streamed.len()
    );
    // The first piece only has to precede the whole body: the dispatch is
    // time-batched, so a slow machine may hand over more than one read at a
    // time. Asserting the exact first-read length made the test flaky.
    assert!(
        streamed[0].len() < first.len() + second.len(),
        "the first piece should be smaller than the whole body, got {} of {}",
        streamed[0].len(),
        first.len() + second.len()
    );
    assert_eq!(streamed.join(""), format!("{first}{second}"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancels_a_streaming_request() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Cancel", "type": "collection" }"#,
    )
    .unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let _ = stream.read(&mut buffer);
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        );
        for tick in 0..20 {
            if write!(stream, "data: tick {tick}\n\n").is_err() {
                break;
            }
            let _ = std::io::Write::flush(&mut stream);
            thread::sleep(std::time::Duration::from_millis(150));
        }
    });

    let collection = apicat_core::collection::load_collection(&dir).unwrap();
    let mut request = apicat_core::bru::parse_request(&format!(
        "meta {{\n  name: Stream\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/events\n  body: none\n  auth: none\n}}\n"
    ));
    request.timeout_ms = Some(5000);

    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = cancel.clone();
    thread::spawn(move || {
        thread::sleep(std::time::Duration::from_millis(400));
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    });

    let options = RunOptions {
        timeout_ms: Some(5000),
        cancel: Some(cancel),
        ..RunOptions::default()
    };
    let run = apicat_core::runner::run_single(
        &collection,
        &dir.join("Stream.bru"),
        &request,
        None,
        &[],
        &options,
    );
    server.join().unwrap();

    assert!(
        !run.success,
        "a cancelled run must not report success: {:?}",
        run.error
    );
    assert!(
        run.error.as_deref().unwrap_or("").contains("cancelled"),
        "unexpected error: {:?}",
        run.error
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn uses_http2_prior_knowledge_when_configured() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "H2", "type": "collection", "http": { "version": "http2" } }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Ping.bru"),
        format!(
            "meta {{\n  name: Ping\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/ping\n  body: none\n  auth: none\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let read = stream.read(&mut buffer).unwrap();
        let request = String::from_utf8_lossy(&buffer[..read]).to_string();
        assert!(
            request.starts_with("PRI * HTTP/2.0"),
            "the client did not send the h2 preface: {request:?}"
        );
        // A raw TCP server cannot answer a real h2 exchange; dropping the
        // connection is expected to fail the run.
    });

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    server.join().unwrap();
    assert_eq!(summary.runs.len(), 1);
    assert!(
        !summary.runs[0].success,
        "a raw tcp server cannot complete an h2 exchange"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancels_a_batch_and_marks_remaining_skipped() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Batch", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("First.bru"),
        format!(
            "meta {{\n  name: First\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/events\n  body: none\n  auth: none\n}}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("Second.bru"),
        format!(
            "meta {{\n  name: Second\n  type: http\n  seq: 2\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/other\n  body: none\n  auth: none\n}}\n"
        ),
    )
    .unwrap();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 8192];
        let _ = stream.read(&mut buffer);
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        );
        for tick in 0..30 {
            if write!(stream, "data: tick {tick}\n\n").is_err() {
                break;
            }
            let _ = std::io::Write::flush(&mut stream);
            thread::sleep(std::time::Duration::from_millis(150));
        }
    });

    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = cancel.clone();
    thread::spawn(move || {
        thread::sleep(std::time::Duration::from_millis(400));
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    });

    let options = RunOptions {
        timeout_ms: Some(5000),
        cancel: Some(cancel),
        ..RunOptions::default()
    };
    let summary = run_path(&dir, &options).unwrap();
    server.join().unwrap();

    assert!(summary.cancelled, "the summary must report the cancel");
    assert_eq!(summary.runs.len(), 2);
    assert!(!summary.runs[0].success, "the streaming run was cancelled");
    assert!(
        summary.runs[0]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("cancelled"),
        "unexpected first error: {:?}",
        summary.runs[0].error
    );
    assert!(summary.runs[1].skipped, "the second request never started");
    assert_eq!(summary.skipped(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn iterates_a_csv_data_file_row_by_row() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Test Collection", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("environments").join("Local.bru"),
        format!("vars {{\n  base: http://127.0.0.1:{port}\n}}\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("Hello.bru"),
        "meta {\n  name: Hello\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{base}}/hello?name={{name}}\n  body: none\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("data.csv"),
        "name,age\nalice,30\nbob,40\n\"comma, name\",50\n",
    )
    .unwrap();

    thread::spawn(move || {
        for expected in ["name=alice", "name=bob", "name=comma,%20name"] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 8192];
            let read = stream.read(&mut buffer).unwrap();
            let text = String::from_utf8_lossy(&buffer[..read]).to_lowercase();
            assert!(
                text.starts_with("get /hello?") && text.contains(expected),
                "expected query {expected} in: {text}"
            );
            let body = r#"{"ok":true}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        }
    });

    let summary = run_path(
        &dir,
        &RunOptions {
            environment: Some("Local".to_string()),
            data_file: Some(dir.join("data.csv")),
            ..RunOptions::default()
        },
    )
    .unwrap();
    assert_eq!(summary.runs.len(), 3, "one run per CSV row");
    assert_eq!(summary.runs[0].iteration, 1);
    assert_eq!(summary.runs[2].iteration, 3);
    assert!(summary.runs.iter().all(|run| run.success));
    drop(summary);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn runs_the_collection_once_per_iteration() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Test Collection", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Hello.bru"),
        format!(
            "meta {{\n  name: Hello\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/hi\n  body: none\n}}\n"
        ),
    )
    .unwrap();

    thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer);
            let body = "ok";
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });

    let summary = run_path(
        &dir,
        &RunOptions {
            iterations: 2,
            ..RunOptions::default()
        },
    )
    .unwrap();
    assert_eq!(summary.runs.len(), 2, "one run per iteration");
    assert_eq!(summary.runs[0].iteration, 1);
    assert_eq!(summary.runs[1].iteration, 2);
    assert!(summary.runs.iter().all(|run| run.success));
    drop(summary);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The official precedence, lowest first: global environment < collection <
/// environment < folder < request < prompt. The requests point at a closed
/// port on purpose; only the interpolated URL is checked.
#[test]
fn merges_variable_scopes_in_official_precedence() {
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Test Collection", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("collection.bru"),
        "vars {\n  scope: collection\n  shared: from-collection\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("environments").join("Local.bru"),
        "vars {\n  scope: environment\n  shared: from-environment\n}\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(
        dir.join("sub").join("folder.bru"),
        "vars:pre-request {\n  scope: folder\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Prompted.bru"),
        "meta {\n  name: Prompted\n  type: http\n}\n\nget {\n  url: http://127.0.0.1:9/{{?scope}}\n  body: none\n}\n\nvars:pre-request {\n  scope: request\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("sub").join("Inherited.bru"),
        "meta {\n  name: Inherited\n  type: http\n}\n\nget {\n  url: http://127.0.0.1:9/{{scope}}\n  body: none\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("GlobalOnly.bru"),
        "meta {\n  name: GlobalOnly\n  type: http\n}\n\nget {\n  url: http://127.0.0.1:9/{{g-only}}\n  body: none\n}\n",
    )
    .unwrap();

    let mut globals = apicat_core::GlobalEnvironments::default();
    globals.environments.push(apicat_core::Environment {
        name: "G".into(),
        vars: {
            use apicat_core::KeyValue;
            vec![
                KeyValue::new("scope", "global"),
                KeyValue::new("g-only", "gval"),
            ]
        },
        ..apicat_core::Environment::default()
    });
    globals.active = Some("G".into());
    apicat_core::globals::set_shared(globals);

    // The prompt value rides through the desktop app's single-send path.
    let collection = apicat_core::load_collection(&dir).unwrap();
    let prompted_path = dir.join("Prompted.bru");
    let prompted = apicat_core::read_request(&prompted_path).unwrap();
    let prompted_run = apicat_core::run_single(
        &collection,
        &prompted_path,
        &prompted,
        Some("Local"),
        &[],
        &RunOptions {
            prompt_vars: vec![("?scope".into(), "prompt".into())],
            ..RunOptions::default()
        },
    );

    let summary = run_path(
        &dir,
        &RunOptions {
            environment: Some("Local".into()),
            ..RunOptions::default()
        },
    )
    .unwrap();

    apicat_core::globals::set_shared(apicat_core::GlobalEnvironments::default());

    assert!(
        prompted_run.url.ends_with("/prompt"),
        "prompt wins: {}",
        prompted_run.url
    );
    let find = |name: &str| {
        summary
            .runs
            .iter()
            .find(|run| run.name == name)
            .unwrap_or_else(|| panic!("missing run {name}"))
    };
    assert!(
        find("Inherited").url.ends_with("/folder"),
        "folder beats environment, which beats collection: {}",
        find("Inherited").url
    );
    assert!(
        find("GlobalOnly").url.ends_with("/gval"),
        "global env feeds its own keys: {}",
        find("GlobalOnly").url
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A batch cannot stop to ask for prompt values, so the request is skipped
/// with a note instead of being sent with unresolved placeholders.
#[test]
fn skips_prompt_variable_requests_in_a_batch() {
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Test Collection", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Asked.bru"),
        "meta {\n  name: Asked\n  type: http\n}\n\nget {\n  url: http://127.0.0.1:9/{{?token}}\n  body: none\n}\n",
    )
    .unwrap();

    let summary = run_path(&dir, &RunOptions::default()).unwrap();
    assert_eq!(summary.runs.len(), 1);
    let run = &summary.runs[0];
    assert!(run.skipped);
    assert!(!run.success);
    assert!(run
        .error
        .as_deref()
        .is_some_and(|error| error.contains("prompt")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The runner's include/exclude tag filters, with folder tags cascading into
/// the requests below them.
#[test]
fn filters_requests_by_tags() {
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Test Collection", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("api")).unwrap();
    std::fs::write(
        dir.join("api").join("folder.bru"),
        "meta {\n  tags: [\n    api\n  ]\n}\n",
    )
    .unwrap();
    for (name, tags) in [("TaggedA", "  tags: [\n    a\n  ]"), ("Untagged", "")] {
        let meta = if tags.is_empty() {
            String::new()
        } else {
            format!("  {tags}\n")
        };
        std::fs::write(
            dir.join(format!("{name}.bru")),
            format!("meta {{\n  name: {name}\n  type: http\n{meta}}}\n\nget {{\n  url: http://127.0.0.1:9/\n  body: none\n}}\n"),
        )
        .unwrap();
    }
    // Inside the api folder: inherits the folder tag.
    std::fs::write(
        dir.join("api").join("Nested.bru"),
        "meta {\n  name: Nested\n  type: http\n}\n\nget {\n  url: http://127.0.0.1:9/\n  body: none\n}\n",
    )
    .unwrap();

    let run = |include: &[&str], exclude: &[&str]| {
        run_path(
            &dir,
            &RunOptions {
                include_tags: include.iter().map(|s| s.to_string()).collect(),
                exclude_tags: exclude.iter().map(|s| s.to_string()).collect(),
                ..RunOptions::default()
            },
        )
        .unwrap()
        .runs
        .iter()
        .map(|run| run.name.clone())
        .collect::<Vec<_>>()
    };

    let mut names = run(&["api"], &[]);
    names.sort();
    assert_eq!(names, vec!["Nested"], "include picks the folder tag too");

    let mut names = run(&["a"], &[]);
    names.sort();
    assert_eq!(
        names,
        vec!["TaggedA"],
        "include matches the request's own tag"
    );

    let mut names = run(&[], &["api"]);
    names.sort();
    assert_eq!(
        names,
        vec!["TaggedA", "Untagged"],
        "exclude drops the folder subtree"
    );

    let names = run(&["missing"], &[]);
    assert!(names.is_empty(), "an unknown include tag matches nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Writes `name` as a request hitting `path` on the test server, with `seq`
/// deciding the order a target lists it in.
fn write_request(dir: &std::path::Path, name: &str, seq: u32, port: u16, path: &str) {
    std::fs::write(
        dir.join(format!("{name}.bru")),
        format!(
            "meta {{\n  name: {name}\n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: http://127.0.0.1:{port}{path}\n  body: none\n}}\n"
        ),
    )
    .unwrap();
}

/// The selection panel's list: the same requests a run covers, in run order,
/// with the folder each request sits in.
#[test]
fn lists_the_requests_the_selection_panel_offers() {
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Panel", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("api").join("v1")).unwrap();
    write_request(&dir, "Root", 1, 9, "/root");
    write_request(&dir.join("api").join("v1"), "Nested", 1, 9, "/nested");

    let targets = apicat_core::runner::list_targets(&dir, true).unwrap();
    let listed: Vec<(&str, &str)> = targets
        .iter()
        .map(|target| (target.name.as_str(), target.folder.as_str()))
        .collect();
    assert_eq!(
        listed,
        vec![("Nested", "api/v1"), ("Root", "")],
        "folders come first, as the official flatten lists them, each request with its folder path"
    );
    assert!(targets.iter().all(|target| target.path.is_file()));
    assert!(targets.iter().all(|target| target.method == "GET"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A selection runs the ticked requests only, in the panel's order rather than
/// the collection's.
#[test]
fn runs_only_the_selected_requests_in_panel_order() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Selection", "type": "collection" }"#,
    )
    .unwrap();
    write_request(&dir, "Alpha", 1, port, "/alpha");
    write_request(&dir, "Beta", 2, port, "/beta");
    write_request(&dir, "Gamma", 3, port, "/gamma");

    let server = thread::spawn(move || {
        let mut seen = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 4096];
            let read = stream.read(&mut buffer).unwrap();
            seen.push(String::from_utf8_lossy(&buffer[..read]).to_string());
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
            )
            .unwrap();
        }
        seen
    });

    let summary = run_path(
        &dir,
        &RunOptions {
            selected_paths: vec![dir.join("Gamma.bru"), dir.join("Alpha.bru")],
            ..RunOptions::default()
        },
    )
    .unwrap();
    let seen = server.join().unwrap();

    assert_eq!(
        summary
            .runs
            .iter()
            .map(|run| run.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Gamma", "Alpha"],
        "only the ticked requests run, in the panel's order"
    );
    assert!(seen[0].starts_with("GET /gamma "), "{}", seen[0]);
    assert!(seen[1].starts_with("GET /alpha "), "{}", seen[1]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A path the opened target does not cover never runs, so a selection left
/// over from another folder cannot send anything unexpected.
#[test]
fn ignores_selected_paths_outside_the_target() {
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Selection", "type": "collection" }"#,
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("api")).unwrap();
    write_request(&dir, "Outside", 1, 9, "/outside");
    write_request(&dir.join("api"), "Inside", 1, 9, "/inside");

    let summary = run_path(
        &dir.join("api"),
        &RunOptions {
            selected_paths: vec![dir.join("Outside.bru")],
            ..RunOptions::default()
        },
    )
    .unwrap();
    assert!(
        summary.runs.is_empty(),
        "a request outside the opened folder is not run: {:?}",
        summary
            .runs
            .iter()
            .map(|run| run.name.clone())
            .collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// With a concurrency above one the requests run in parallel but arrive in
/// target order, and the counts follow.
#[test]
fn runs_several_requests_at_once_in_target_order() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Concurrent", "type": "collection" }"#,
    )
    .unwrap();
    for (seq, name) in [(1, "One"), (2, "Two"), (3, "Three")] {
        write_request(&dir, name, seq, port, &format!("/{}", name.to_lowercase()));
    }

    // Holding every connection before answering keeps the requests in flight
    // together: a sequential run would stall here until each one is served.
    let server = thread::spawn(move || {
        let mut streams = Vec::new();
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer).unwrap();
            streams.push(stream);
        }
        for mut stream in streams {
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
            )
            .unwrap();
        }
    });

    let summary = run_path(
        &dir,
        &RunOptions {
            concurrency: 3,
            ..RunOptions::default()
        },
    )
    .unwrap();
    server.join().unwrap();

    assert_eq!(
        summary
            .runs
            .iter()
            .map(|run| run.name.as_str())
            .collect::<Vec<_>>(),
        vec!["One", "Two", "Three"],
        "results stay in target order"
    );
    assert!(summary.runs.iter().all(|run| run.success), "{:?}", summary);
    assert_eq!(summary.passed(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Cancelling a concurrent run lists the requests that never started as
/// skipped, as a sequential run does.
#[test]
fn cancels_a_concurrent_run_before_it_starts() {
    let dir = temp_collection();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Concurrent", "type": "collection" }"#,
    )
    .unwrap();
    for seq in 1..=3 {
        write_request(&dir, &format!("Request {seq}"), seq, 9, "/x");
    }

    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let summary = run_path(
        &dir,
        &RunOptions {
            concurrency: 2,
            cancel: Some(cancel),
            ..RunOptions::default()
        },
    )
    .unwrap();

    assert!(summary.cancelled, "the summary reports the cancel");
    assert_eq!(summary.runs.len(), 3);
    assert_eq!(summary.skipped(), 3);
    assert!(summary.runs.iter().all(|run| run.skipped));
    let _ = std::fs::remove_dir_all(&dir);
}
