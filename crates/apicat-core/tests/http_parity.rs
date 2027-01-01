//! Request sending parity with the official Bruno behaviour: redirects,
//! request settings, URL building, default headers, body comments and the
//! HTTP version selection. All tests use local loopback servers.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread;

use apicat_core::collection::{load_collection, read_request};
use apicat_core::runner::{run_single, RunOptions};

fn temp_collection() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("apicat-http-parity-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("environments")).unwrap();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Parity", "type": "collection" }"#,
    )
    .unwrap();
    dir
}

fn read_http_request(stream: &mut std::net::TcpStream) -> String {
    let mut data: Vec<u8> = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let count = match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        data.extend_from_slice(&buffer[..count]);
        if let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..position]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|line| {
                    line.strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            if data.len() >= position + 4 + length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&data).to_string()
}

fn respond(stream: &mut std::net::TcpStream, status: &str, headers: &[(&str, &str)], body: &str) {
    let mut response = format!("HTTP/1.1 {status}\r\n");
    for (name, value) in headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn request_line(request: &str) -> String {
    request.lines().next().unwrap_or("").to_string()
}

fn run_saved(dir: &PathBuf, name: &str, options: &RunOptions) -> apicat_core::runner::RequestRun {
    let collection = load_collection(dir).unwrap();
    let path = dir.join(name);
    let request = read_request(&path).unwrap();
    run_single(
        &collection,
        &path,
        &request,
        options.environment.as_deref(),
        &[],
        options,
    )
}

fn save(dir: &PathBuf, name: &str, text: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path
}

fn get_settings_block(settings: &str, port: u16, path: &str) -> String {
    format!(
        "meta {{\n  name: T\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}{path}\n  body: none\n  auth: none\n}}\n\nsettings {{\n{settings}}}\n"
    )
}

// ---------------------------------------------------------------------------
// Redirects
// ---------------------------------------------------------------------------

fn redirect_chain_server(
    listener: TcpListener,
    expected: usize,
) -> thread::JoinHandle<Vec<String>> {
    thread::spawn(move || {
        let mut lines = Vec::new();
        for _ in 0..expected {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            let line = request_line(&request);
            let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
            lines.push(line);
            match path.as_str() {
                "/chain/0" => respond(&mut stream, "302 Found", &[("Location", "/chain/1")], ""),
                "/chain/1" => respond(&mut stream, "302 Found", &[("Location", "/chain/2")], ""),
                "/chain/2" => respond(&mut stream, "302 Found", &[("Location", "/chain/3")], ""),
                "/chain/3" => respond(&mut stream, "200 OK", &[], "done"),
                _ => respond(&mut stream, "404 Not Found", &[], ""),
            }
        }
        lines
    })
}

#[test]
fn redirects_follow_the_default_limit_of_five() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = redirect_chain_server(listener, 4);
    let dir = temp_collection();
    save(
        &dir,
        "Redirect.bru",
        &get_settings_block("", port, "/chain/0"),
    );
    let run = run_saved(&dir, "Redirect.bru", &RunOptions::default());
    let lines = server.join().unwrap();
    assert_eq!(lines.len(), 4, "all three redirects should be followed");
    assert_eq!(run.status, Some(200));
    assert!(run.success, "{:?}", run.error);
    assert!(run.url.ends_with("/chain/3"), "final url: {}", run.url);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_redirect_limit_stops_and_returns_the_last_redirect_response() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = redirect_chain_server(listener, 2);
    let dir = temp_collection();
    save(
        &dir,
        "Redirect.bru",
        &get_settings_block("  maxRedirects: 1\n", port, "/chain/0"),
    );
    let run = run_saved(&dir, "Redirect.bru", &RunOptions::default());
    let lines = server.join().unwrap();
    assert_eq!(
        lines.len(),
        2,
        "one redirect followed, the second 302 returned: {lines:?}"
    );
    assert_eq!(run.status, Some(302));
    assert!(run.success, "{:?}", run.error);
    assert!(run.url.ends_with("/chain/1"), "final url: {}", run.url);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn follow_redirects_false_returns_the_first_redirect_response() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = redirect_chain_server(listener, 1);
    let dir = temp_collection();
    save(
        &dir,
        "Redirect.bru",
        &get_settings_block("  followRedirects: false\n", port, "/chain/0"),
    );
    let run = run_saved(&dir, "Redirect.bru", &RunOptions::default());
    let lines = server.join().unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(run.status, Some(302));
    assert!(run.error.is_none(), "{:?}", run.error);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_post_turns_into_get_on_303_but_keeps_its_body_on_307() {
    for (status, keep) in [("303 See Other", false), ("307 Temporary Redirect", true)] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            respond(&mut stream, status, &[("Location", "/after")], "");
            let (mut stream, _) = listener.accept().unwrap();
            let after = read_http_request(&mut stream);
            respond(&mut stream, "200 OK", &[], "ok");
            (request, after)
        });
        let dir = temp_collection();
        save(
            &dir,
            "Post.bru",
            &format!(
                "meta {{\n  name: Post\n  type: http\n  seq: 1\n}}\n\npost {{\n  url: http://127.0.0.1:{port}/before\n  body: json\n  auth: none\n}}\n\nbody:json {{\n  {{\"a\": 1}}\n}}\n"
            ),
        );
        let run = run_saved(&dir, "Post.bru", &RunOptions::default());
        let (before, after) = server.join().unwrap();
        assert!(before.starts_with("POST /before "), "{before}");
        assert_eq!(run.status, Some(200));
        if keep {
            assert!(
                after.starts_with("POST /after "),
                "307 kept method: {after}"
            );
            assert!(after.contains("\"a\": 1"), "307 kept body: {after}");
        } else {
            assert!(after.starts_with("GET /after "), "303 became GET: {after}");
            assert!(
                !after.to_ascii_lowercase().contains("content-type:"),
                "{after}"
            );
            assert!(!after.contains("\"a\": 1"), "303 dropped body: {after}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn forward_authorization_header_controls_cross_origin_auth() {
    for (forward, should_have) in [(None, true), (Some(false), false)] {
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        let target_port = target.local_addr().unwrap().port();
        let origin = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin_port = origin.local_addr().unwrap().port();
        let target_server = thread::spawn(move || {
            let (mut stream, _) = target.accept().unwrap();
            let request = read_http_request(&mut stream);
            respond(&mut stream, "200 OK", &[], "ok");
            request
        });
        let origin_server = thread::spawn(move || {
            let (mut stream, _) = origin.accept().unwrap();
            let _ = read_http_request(&mut stream);
            respond(
                &mut stream,
                "302 Found",
                &[(
                    "Location",
                    &format!("http://127.0.0.1:{target_port}/target"),
                )],
                "",
            );
        });
        let dir = temp_collection();
        let settings = match forward {
            Some(value) => format!("  forwardAuthorizationHeader: {value}\n"),
            None => String::new(),
        };
        save(
            &dir,
            "Auth.bru",
            &format!(
                "meta {{\n  name: Auth\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{origin_port}/start\n  body: none\n  auth: bearer\n}}\n\nauth:bearer {{\n  token: secret\n}}\n\nsettings {{\n{settings}}}\n"
            ),
        );
        let run = run_saved(&dir, "Auth.bru", &RunOptions::default());
        origin_server.join().unwrap();
        let target_request = target_server.join().unwrap();
        assert_eq!(run.status, Some(200), "{:?}", run.error);
        let has_auth = target_request
            .to_ascii_lowercase()
            .contains("authorization: bearer secret");
        assert_eq!(
            has_auth, should_have,
            "forward={forward:?}: {target_request}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---------------------------------------------------------------------------
// URL building: encodeUrl, schemeless URL, path params, API key query
// ---------------------------------------------------------------------------

#[test]
fn encode_url_toggle_encodes_the_query_like_the_official_encoder() {
    for (encode, expected_path) in [(true, "/echo?q=%2520"), (false, "/echo?q=%20")] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            respond(&mut stream, "200 OK", &[], "ok");
            request_line(&request)
        });
        let dir = temp_collection();
        save(
            &dir,
            "Encode.bru",
            &get_settings_block(&format!("  encodeUrl: {encode}\n"), port, "/echo?q=%20"),
        );
        let run = run_saved(&dir, "Encode.bru", &RunOptions::default());
        let line = server.join().unwrap();
        assert_eq!(run.status, Some(200), "{:?}", run.error);
        assert!(
            line.contains(expected_path),
            "encode={encode}: expected {expected_path} in {line}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_url_without_a_scheme_is_sent_over_http_and_path_params_replace_full_segments() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_http_request(&mut stream);
        respond(&mut stream, "200 OK", &[], "ok");
        request_line(&request)
    });
    let dir = temp_collection();
    save(
        &dir,
        "Path.bru",
        &format!(
            "meta {{\n  name: Path\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: 127.0.0.1:{port}/users/:id/posts/:id2\n  body: none\n  auth: none\n}}\n\nparams:path {{\n  id: 42\n  id2: nine\n}}\n"
        ),
    );
    let run = run_saved(&dir, "Path.bru", &RunOptions::default());
    let line = server.join().unwrap();
    assert_eq!(run.status, Some(200), "{:?}", run.error);
    assert!(
        line.starts_with("GET /users/42/posts/nine "),
        "unexpected request line: {line}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_query_table_is_not_duplicated_and_legacy_table_only_files_still_work() {
    // Official files mirror the query in the URL; the params table must not
    // be appended a second time.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let mut lines = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            lines.push(request_line(&request));
            respond(&mut stream, "200 OK", &[], "ok");
        }
        lines
    });
    let dir = temp_collection();
    save(
        &dir,
        "Mirrored.bru",
        &format!(
            "meta {{\n  name: Mirrored\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/mirrored?a=1&b=2\n  body: none\n  auth: none\n}}\n\nparams:query {{\n  a: 1\n  b: 2\n}}\n"
        ),
    );
    save(
        &dir,
        "Legacy.bru",
        &format!(
            "meta {{\n  name: Legacy\n  type: http\n  seq: 2\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/legacy\n  body: none\n  auth: none\n}}\n\nparams:query {{\n  q: 42\n}}\n"
        ),
    );
    let mirrored = run_saved(&dir, "Mirrored.bru", &RunOptions::default());
    let legacy = run_saved(&dir, "Legacy.bru", &RunOptions::default());
    let lines = server.join().unwrap();
    assert_eq!(mirrored.status, Some(200));
    assert_eq!(legacy.status, Some(200));
    assert_eq!(lines[0], "GET /mirrored?a=1&b=2 HTTP/1.1", "{lines:?}");
    assert_eq!(lines[1], "GET /legacy?q=42 HTTP/1.1", "{lines:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn api_key_query_placement_replaces_an_existing_parameter() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_http_request(&mut stream);
        respond(&mut stream, "200 OK", &[], "ok");
        request_line(&request)
    });
    let dir = temp_collection();
    save(
        &dir,
        "ApiKey.bru",
        &format!(
            "meta {{\n  name: Key\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/x?api_key=old&keep=1\n  body: none\n  auth: apikey\n}}\n\nauth:apikey {{\n  key: api_key\n  value: new\n  placement: queryparams\n}}\n"
        ),
    );
    let run = run_saved(&dir, "ApiKey.bru", &RunOptions::default());
    let line = server.join().unwrap();
    assert_eq!(run.status, Some(200), "{:?}", run.error);
    assert_eq!(
        line, "GET /x?api_key=new&keep=1 HTTP/1.1",
        "set semantics keep one key"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Bodies, headers, timeout and HTTP version
// ---------------------------------------------------------------------------

#[test]
fn json_body_comments_are_stripped_before_sending() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_http_request(&mut stream);
        respond(&mut stream, "200 OK", &[], "ok");
        request
    });
    let dir = temp_collection();
    save(
        &dir,
        "Json.bru",
        &format!(
            "meta {{\n  name: Json\n  type: http\n  seq: 1\n}}\n\npost {{\n  url: http://127.0.0.1:{port}/json\n  body: json\n  auth: none\n}}\n\nbody:json {{\n  {{\n    // a comment\n    \"a\": 1, /* block */\n    \"b\": \"http://keep\" // trailing\n  }}\n}}\n"
        ),
    );
    let run = run_saved(&dir, "Json.bru", &RunOptions::default());
    let request = server.join().unwrap();
    assert_eq!(run.status, Some(200), "{:?}", run.error);
    let (_, body) = request.split_once("\r\n\r\n").unwrap();
    assert!(!body.contains("a comment"), "{body}");
    assert!(!body.contains("/* block */"), "{body}");
    assert!(body.contains("\"http://keep\""), "{body}");
    serde_json::from_str::<serde_json::Value>(body).expect("the sent JSON parses");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn official_default_headers_are_sent_and_omit_headers_removes_user_agent() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let mut requests = Vec::new();
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            requests.push(read_http_request(&mut stream));
            respond(&mut stream, "200 OK", &[], "ok");
        }
        requests
    });
    let dir = temp_collection();
    save(&dir, "Defaults.bru", &get_settings_block("", port, "/a"));
    save(
        &dir,
        "Omitted.bru",
        &get_settings_block("  omitHeaders: [\n    User-Agent\n  ]\n", port, "/b"),
    );
    save(
        &dir,
        "OmittedEncoding.bru",
        &get_settings_block("  omitHeaders: [\n    Accept-Encoding\n  ]\n", port, "/c"),
    );
    run_saved(&dir, "Defaults.bru", &RunOptions::default());
    run_saved(&dir, "Omitted.bru", &RunOptions::default());
    run_saved(&dir, "OmittedEncoding.bru", &RunOptions::default());
    let requests = server.join().unwrap();
    let first = requests[0].to_ascii_lowercase();
    assert!(
        first.contains("accept: application/json, text/plain, */*"),
        "{first}"
    );
    assert!(first.contains("user-agent: bruno-runtime/"), "{first}");
    assert!(
        first.contains("accept-encoding: gzip, compress, deflate, br"),
        "{first}"
    );
    assert!(first.contains("connection: keep-alive"), "{first}");
    let second = requests[1].to_ascii_lowercase();
    assert!(!second.contains("user-agent:"), "{second}");
    assert!(
        second.contains("accept: application/json, text/plain, */*"),
        "{second}"
    );
    let third = requests[2].to_ascii_lowercase();
    assert!(!third.contains("accept-encoding:"), "{third}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn request_timeout_defaults_to_no_timeout_and_inherit_uses_the_preference() {
    // Settings `timeout: 0` overrides the preference and waits for a slow
    // response; a file without a settings block inherits the preference.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            let slow = request_line(&request).contains("/slow");
            if slow {
                thread::sleep(std::time::Duration::from_millis(400));
            }
            respond(&mut stream, "200 OK", &[], "ok");
        }
    });
    let dir = temp_collection();
    save(
        &dir,
        "Override.bru",
        &get_settings_block("  timeout: 0\n", port, "/slow"),
    );
    save(
        &dir,
        "Inherit.bru",
        &format!(
            "meta {{\n  name: Inherit\n  type: http\n  seq: 2\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/slow\n  body: none\n  auth: none\n}}\n"
        ),
    );
    let options = RunOptions {
        timeout_ms: Some(120),
        ..RunOptions::default()
    };
    let override_run = run_saved(&dir, "Override.bru", &options);
    let inherit_run = run_saved(&dir, "Inherit.bru", &options);
    server.join().unwrap();
    assert!(
        override_run.success,
        "timeout 0 must wait, not time out: {:?}",
        override_run.error
    );
    assert!(
        !inherit_run.success,
        "the inherited preference timeout should abort the slow request"
    );
    assert!(
        inherit_run
            .error
            .as_deref()
            .unwrap_or("")
            .to_lowercase()
            .contains("timed out")
            || inherit_run
                .error
                .as_deref()
                .unwrap_or("")
                .to_lowercase()
                .contains("timeout"),
        "unexpected timeout error: {:?}",
        inherit_run.error
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn http_version_defaults_to_http11_and_uses_the_official_collection_slot() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_http_request(&mut stream);
        respond(&mut stream, "200 OK", &[], "ok");
        request_line(&request)
    });
    let dir = temp_collection();
    save(
        &dir,
        "Default.bru",
        &format!(
            "meta {{\n  name: Default\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/ping\n  body: none\n  auth: none\n}}\n"
        ),
    );
    let run = run_saved(&dir, "Default.bru", &RunOptions::default());
    let line = server.join().unwrap();
    assert_eq!(run.status, Some(200), "{:?}", run.error);
    assert!(
        line.starts_with("GET /ping HTTP/1.1"),
        "the default must be HTTP/1.1: {line}"
    );

    // The official requestSettings.http.httpVersion slot selects h2.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let h2 = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0u8; 64];
        let read = stream.read(&mut buffer).unwrap_or(0);
        String::from_utf8_lossy(&buffer[..read]).to_string()
    });
    let dir2 = temp_collection();
    std::fs::write(
        dir2.join("bruno.json"),
        format!(
            r#"{{ "version": "1", "name": "Parity", "type": "collection", "requestSettings": {{ "http": {{ "httpVersion": "2" }} }} }}"#
        ),
    )
    .unwrap();
    save(
        &dir2,
        "H2.bru",
        &format!(
            "meta {{\n  name: H2\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/ping\n  body: none\n  auth: none\n}}\n"
        ),
    );
    let _ = run_saved(&dir2, "H2.bru", &RunOptions::default());
    let preface = h2.join().unwrap();
    assert!(
        preface.starts_with("PRI * HTTP/2.0"),
        "the official collection slot selects HTTP/2: {preface:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

// ---------------------------------------------------------------------------
// Scripts in the request pipeline
// ---------------------------------------------------------------------------

#[test]
fn a_pre_request_script_error_aborts_without_sending() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let dir = temp_collection();
    save(
        &dir,
        "Broken.bru",
        &format!(
            "meta {{\n  name: Broken\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/x\n  body: none\n  auth: none\n}}\n\nscript:pre-request {{\n  throw new Error(\"boom\");\n}}\n"
        ),
    );
    let run = run_saved(&dir, "Broken.bru", &RunOptions::default());
    assert!(run.error.is_some(), "{:?}", run.error);
    assert!(
        run.error.as_deref().unwrap_or("").contains("boom"),
        "{:?}",
        run.error
    );
    assert_eq!(run.status, None, "no request must be sent");
    thread::sleep(std::time::Duration::from_millis(50));
    assert!(
        listener.accept().is_err(),
        "the listener must not receive a connection"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pre_request_script_can_skip_the_request() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let dir = temp_collection();
    save(
        &dir,
        "Skipped.bru",
        &format!(
            "meta {{\n  name: Skipped\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/x\n  body: none\n  auth: none\n}}\n\nscript:pre-request {{\n  bru.runner.skipRequest();\n}}\n"
        ),
    );
    let run = run_saved(&dir, "Skipped.bru", &RunOptions::default());
    assert!(run.skipped, "the script must skip the request");
    assert_eq!(run.status, None);
    thread::sleep(std::time::Duration::from_millis(50));
    assert!(listener.accept().is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn script_env_updates_reach_the_request_and_post_vars_run_before_the_script() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let server = thread::spawn(move || {
        for _ in 0..200 {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    let request = read_http_request(&mut stream);
                    respond(
                        &mut stream,
                        "200 OK",
                        &[("Content-Type", "application/json")],
                        r#"{"value":"v1"}"#,
                    );
                    return request_line(&request);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(25));
                }
                Err(error) => panic!("accept failed: {error}"),
            }
        }
        panic!("the request was never sent");
    });
    let dir = temp_collection();
    std::fs::write(
        dir.join("environments").join("Local.bru"),
        format!(
            "meta {{\n  name: Local\n  type: environment\n}}\n\nvars {{\n  token: old\n  base: http://127.0.0.1:{port}\n}}\n"
        ),
    )
    .unwrap();
    save(
        &dir,
        "Scripted.bru",
        "meta {\n  name: Scripted\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{base}}/hello?token={{token}}\n  body: none\n  auth: none\n}\n\nvars:post-response {\n  token: $res.body.value\n}\n\nscript:pre-request {\n  bru.setEnvVar(\"token\", \"new\");\n  bru.setVar(\"marker\", \"m\");\n}\n\nscript:post-response {\n  bru.setVar(\"token\", \"script-\" + bru.getVar(\"token\"));\n  res.setBody({ value: \"changed\" });\n}\n\nassert {\n  res.body.value: eq changed\n}\n\ntests {\n  test(\"res.setBody reaches the tests\", function() {\n    expect(res.getBody().value).to.equal(\"changed\");\n  });\n}\n",
    );
    let run = run_saved(
        &dir,
        "Scripted.bru",
        &RunOptions {
            environment: Some("Local".into()),
            ..RunOptions::default()
        },
    );
    assert!(
        run.error.is_none(),
        "unexpected request error: {:?} logs {:?}",
        run.error,
        run.logs
    );
    let line = server.join().unwrap();
    assert!(
        line.starts_with("GET /hello?token=new "),
        "the env update must be interpolated into the URL: {line}"
    );
    assert!(
        run.success,
        "{:?} {:?} {:?}",
        run.error, run.assertions, run.tests
    );
    assert!(
        run.runtime_vars
            .iter()
            .any(|(key, value)| key == "token" && value == "script-v1"),
        "post-response vars must run before the script: {:?}",
        run.runtime_vars
    );
    let response = run.response.as_ref().expect("response");
    assert!(
        response.text.contains("changed"),
        "the response body reflects res.setBody: {}",
        response.text
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn script_delete_header_suppresses_the_default_header() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_http_request(&mut stream);
        respond(&mut stream, "200 OK", &[], "ok");
        request
    });
    let dir = temp_collection();
    save(
        &dir,
        "DeleteHeader.bru",
        &format!(
            "meta {{\n  name: DeleteHeader\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/x\n  body: none\n  auth: none\n}}\n\nscript:pre-request {{\n  req.deleteHeader(\"User-Agent\");\n}}\n"
        ),
    );
    let run = run_saved(&dir, "DeleteHeader.bru", &RunOptions::default());
    let request = server.join().unwrap().to_ascii_lowercase();
    assert_eq!(run.status, Some(200), "{:?}", run.error);
    assert!(
        !request.contains("user-agent:"),
        "the deleted default User-Agent must not be re-added: {request}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn set_next_request_jumps_to_the_named_request_and_stop_execution_ends_the_run() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let mut lines = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            lines.push(request_line(&request));
            respond(&mut stream, "200 OK", &[], "ok");
        }
        lines
    });
    let dir = temp_collection();
    save(
        &dir,
        "First.bru",
        &format!(
            "meta {{\n  name: First\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/first\n  body: none\n  auth: none\n}}\n\nscript:post-response {{\n  bru.setNextRequest(\"Third\");\n}}\n"
        ),
    );
    save(
        &dir,
        "Second.bru",
        &format!(
            "meta {{\n  name: Second\n  type: http\n  seq: 2\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/second\n  body: none\n  auth: none\n}}\n"
        ),
    );
    save(
        &dir,
        "Third.bru",
        &format!(
            "meta {{\n  name: Third\n  type: http\n  seq: 3\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/third\n  body: none\n  auth: none\n}}\n\nscript:post-response {{\n  bru.runner.stopExecution();\n}}\n"
        ),
    );
    save(
        &dir,
        "Fourth.bru",
        &format!(
            "meta {{\n  name: Fourth\n  type: http\n  seq: 4\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/fourth\n  body: none\n  auth: none\n}}\n"
        ),
    );
    let summary = apicat_core::runner::run_path(&dir, &RunOptions::default()).unwrap();
    let lines = server.join().unwrap();
    assert_eq!(
        lines,
        vec![
            "GET /first HTTP/1.1".to_string(),
            "GET /third HTTP/1.1".to_string()
        ],
        "setNextRequest jumps and stopExecution ends the run"
    );
    assert_eq!(summary.runs.len(), 2);
    assert!(summary.runs.iter().all(|run| run.success));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// OAuth2
// ---------------------------------------------------------------------------

fn oauth2_request(path: &str, port: u16, auth: &str, extra: &str) -> String {
    format!(
        "meta {{\n  name: {path}\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: http://127.0.0.1:{port}/api\n  body: none\n  auth: oauth2\n}}\n\nauth:oauth2 {{\n{auth}}}\n{extra}"
    )
}

#[test]
fn oauth2_additional_parameters_reach_the_token_request() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let mut requests = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            let line = request_line(&request);
            requests.push(request.clone());
            if line.contains("/token") {
                respond(
                    &mut stream,
                    "200 OK",
                    &[("Content-Type", "application/json")],
                    r#"{"access_token":"token-one"}"#,
                );
            } else {
                respond(&mut stream, "200 OK", &[], "ok");
            }
        }
        requests
    });
    let dir = temp_collection();
    let extra = "auth:oauth2:additional_params:access_token_req:headers {\n  X-Token: header-value\n}\n\nauth:oauth2:additional_params:access_token_req:queryparams {\n  extra: query-value\n}\n\nauth:oauth2:additional_params:access_token_req:body {\n  scope: write\n  audience: api\n}\n";
    save(
        &dir,
        "OAuth2.bru",
        &oauth2_request(
            "OAuth2",
            port,
            &format!(
                "  grant_type: client_credentials\n  access_token_url: http://127.0.0.1:{port}/token?existing=1\n  client_id: cid\n  client_secret: secret\n  scope: read\n  credentials_placement: body\n  token_placement: header\n  token_header_prefix: Bearer\n"
            ),
            extra,
        ),
    );
    let run = run_saved(&dir, "OAuth2.bru", &RunOptions::default());
    assert!(run.success, "{:?}", run.error);
    let requests = server.join().unwrap();
    let token_request = requests
        .iter()
        .find(|request| request_line(request).contains("/token"))
        .expect("token request");
    let lower = token_request.to_ascii_lowercase();
    assert!(lower.contains("x-token: header-value"), "{lower}");
    assert!(
        request_line(token_request).contains("/token?existing=1&extra=query-value"),
        "{}",
        request_line(token_request)
    );
    assert!(token_request.contains("audience=api"), "{token_request}");
    assert!(token_request.contains("scope=write"), "{token_request}");
    assert!(!token_request.contains("scope=read"), "{token_request}");
    let api_request = requests
        .iter()
        .find(|request| request_line(request).contains("/api"))
        .expect("api request");
    assert!(
        api_request
            .to_ascii_lowercase()
            .contains("authorization: bearer token-one"),
        "{api_request}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn oauth2_selects_the_token_source_and_keys_credentials_by_id() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let mut token_calls = 0;
        let mut authorizations = Vec::new();
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            let line = request_line(&request);
            if line.contains("/token") {
                token_calls += 1;
                respond(
                    &mut stream,
                    "200 OK",
                    &[("Content-Type", "application/json")],
                    r#"{"access_token":"access-value","id_token":"id-value"}"#,
                );
            } else {
                let lower = request.to_ascii_lowercase();
                authorizations.push(lower);
                respond(&mut stream, "200 OK", &[], "ok");
            }
        }
        (token_calls, authorizations)
    });
    let dir = temp_collection();
    for (name, credentials_id) in [("First", "one"), ("Second", "two")] {
        save(
            &dir,
            &format!("{name}.bru"),
            &oauth2_request(
                name,
                port,
                &format!(
                    "  grant_type: client_credentials\n  access_token_url: http://127.0.0.1:{port}/token\n  client_id: cid\n  client_secret: secret\n  credentials_id: {credentials_id}\n  credentials_placement: body\n  token_source: id_token\n  token_placement: header\n  token_header_prefix: Bearer\n"
                ),
                "",
            ),
        );
    }
    assert!(run_saved(&dir, "First.bru", &RunOptions::default()).success);
    assert!(run_saved(&dir, "Second.bru", &RunOptions::default()).success);
    let (token_calls, authorizations) = server.join().unwrap();
    assert_eq!(token_calls, 2, "different credentials ids fetch separately");
    assert_eq!(authorizations.len(), 2);
    assert!(
        authorizations
            .iter()
            .all(|request| request.contains("authorization: bearer id-value")),
        "{authorizations:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn oauth2_refreshes_an_expired_token_with_the_refresh_parameters() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let mut requests = Vec::new();
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            let line = request_line(&request);
            requests.push(request.clone());
            if line.contains("/refresh") {
                respond(
                    &mut stream,
                    "200 OK",
                    &[("Content-Type", "application/json")],
                    r#"{"access_token":"refreshed","expires_in":3600}"#,
                );
            } else if line.contains("/token") {
                respond(
                    &mut stream,
                    "200 OK",
                    &[("Content-Type", "application/json")],
                    r#"{"access_token":"first","refresh_token":"r1","expires_in":1}"#,
                );
            } else {
                respond(&mut stream, "200 OK", &[], "ok");
            }
        }
        requests
    });
    let dir = temp_collection();
    let extra = "auth:oauth2:additional_params:refresh_token_req:body {\n  refresh_extra: yes\n}\n\nauth:oauth2:additional_params:refresh_token_req:headers {\n  X-Refresh: header\n}\n";
    save(
        &dir,
        "OAuth2.bru",
        &oauth2_request(
            "OAuth2",
            port,
            &format!(
                "  grant_type: client_credentials\n  access_token_url: http://127.0.0.1:{port}/token\n  refresh_token_url: http://127.0.0.1:{port}/refresh\n  client_id: cid\n  client_secret: secret\n  credentials_placement: body\n  token_placement: header\n  token_header_prefix: Bearer\n  auto_refresh_token: true\n"
            ),
            extra,
        ),
    );
    let first = run_saved(&dir, "OAuth2.bru", &RunOptions::default());
    assert!(first.success, "{:?}", first.error);
    thread::sleep(std::time::Duration::from_millis(1100));
    let second = run_saved(&dir, "OAuth2.bru", &RunOptions::default());
    assert!(second.success, "{:?}", second.error);
    let requests = server.join().unwrap();
    let refresh = requests
        .iter()
        .find(|request| request_line(request).contains("/refresh"))
        .expect("refresh request");
    assert!(refresh.contains("grant_type=refresh_token"), "{refresh}");
    assert!(refresh.contains("refresh_token=r1"), "{refresh}");
    assert!(refresh.contains("refresh_extra=yes"), "{refresh}");
    assert!(
        refresh.to_ascii_lowercase().contains("x-refresh: header"),
        "{refresh}"
    );
    let api_requests: Vec<&String> = requests
        .iter()
        .filter(|request| request_line(request).contains("/api"))
        .collect();
    assert_eq!(api_requests.len(), 2);
    assert!(api_requests[0]
        .to_ascii_lowercase()
        .contains("authorization: bearer first"));
    assert!(api_requests[1]
        .to_ascii_lowercase()
        .contains("authorization: bearer refreshed"));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Cookie preferences
// ---------------------------------------------------------------------------

#[test]
fn cookie_preferences_control_sending_and_storing() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let mut requests = Vec::new();
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_http_request(&mut stream);
            let line = request_line(&request);
            requests.push(request);
            match line.split_whitespace().nth(1).unwrap_or("") {
                "/seed" => respond(
                    &mut stream,
                    "200 OK",
                    &[("Set-Cookie", "sid=abc; Path=/")],
                    "ok",
                ),
                "/quiet" => respond(
                    &mut stream,
                    "200 OK",
                    &[("Set-Cookie", "extra=1; Path=/")],
                    "ok",
                ),
                "/nostore" => respond(
                    &mut stream,
                    "200 OK",
                    &[("Set-Cookie", "temp=2; Path=/")],
                    "ok",
                ),
                _ => respond(&mut stream, "200 OK", &[], "ok"),
            }
        }
        requests
    });
    let dir = temp_collection();
    for path in ["/seed", "/quiet", "/nostore", "/final"] {
        save(
            &dir,
            &format!("R{}.bru", &path[1..]),
            &format!(
                "meta {{\n  name: {}\n  type: http\n}}\n\nget {{\n  url: http://127.0.0.1:{port}{path}\n  body: none\n  auth: none\n}}\n",
                &path[1..]
            ),
        );
    }
    assert!(run_saved(&dir, "Rseed.bru", &RunOptions::default()).success);
    let quiet = RunOptions {
        send_cookies: false,
        store_cookies: true,
        ..RunOptions::default()
    };
    assert!(run_saved(&dir, "Rquiet.bru", &quiet).success);
    let nostore = RunOptions {
        send_cookies: true,
        store_cookies: false,
        ..RunOptions::default()
    };
    assert!(run_saved(&dir, "Rnostore.bru", &nostore).success);
    assert!(run_saved(&dir, "Rfinal.bru", &RunOptions::default()).success);
    let requests = server.join().unwrap();
    let lower = |index: usize| requests[index].to_ascii_lowercase();
    assert!(!lower(0).contains("cookie:"), "{}", requests[0]);
    assert!(
        !lower(1).contains("cookie:"),
        "sendCookies=false must not send stored cookies: {}",
        requests[1]
    );
    assert!(
        lower(2).contains("cookie:") && lower(2).contains("sid=abc"),
        "{}",
        requests[2]
    );
    assert!(
        lower(2).contains("extra=1"),
        "storeCookies=true saves cookies even when sending is off: {}",
        requests[2]
    );
    assert!(
        lower(3).contains("sid=abc") && lower(3).contains("extra=1"),
        "{}",
        requests[3]
    );
    assert!(
        !lower(3).contains("temp=2"),
        "storeCookies=false must not save the new cookie: {}",
        requests[3]
    );
    let stored = apicat_core::cookies::list(&dir);
    assert!(stored.iter().any(|cookie| cookie.name == "sid"));
    assert!(stored.iter().any(|cookie| cookie.name == "extra"));
    assert!(!stored.iter().any(|cookie| cookie.name == "temp"));
    let _ = std::fs::remove_dir_all(&dir);
}
