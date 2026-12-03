mod common;

use common::{Fixture, json_error, response, serve_body};
use serde_json::{Value, json};

fn header<'a>(head: &'a [String], name: &str) -> Option<&'a str> {
    head.iter().find_map(|h| {
        let (key, value) = h.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

#[test]
fn get_prints_the_answer_as_received() {
    let body = r#"[{"uuid":"s1","name":"main"}]"#;
    let (url, server) = serve_body(response("200 OK", body.as_bytes()));
    let f = Fixture::new(&url);
    let out = f.run(&["api", "servers", "--context", "second"]);
    let (head, sent) = server.join().unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(head[0], "GET /api/v1/servers HTTP/1.1");
    assert_eq!(header(&head, "authorization"), Some("Bearer second-secret"));
    assert_eq!(sent, "");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("{body}\n"));
}

#[test]
fn fields_become_a_json_body_and_a_post() {
    let (url, server) = serve_body(response("201 Created", br#"{"uuid":"p1"}"#));
    let f = Fixture::new(&url);
    let out = f.run(&[
        "api",
        "/api/v1/projects",
        "--context",
        "second",
        "-F",
        "name=shop",
        "-F",
        "count=2",
        "-F",
        "on=true",
        "-f",
        "id=7",
    ]);
    let (head, sent) = server.join().unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(head[0], "POST /api/v1/projects HTTP/1.1");
    assert_eq!(header(&head, "content-type"), Some("application/json"));
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"name": "shop", "count": 2, "on": true, "id": "7"})
    );
}

#[test]
fn input_from_stdin_with_a_method() {
    let (url, server) = serve_body(response("200 OK", b""));
    let f = Fixture::new(&url);
    let input = r#"{"data":[{"key":"A","value":"1"}]}"#;
    let out = f.run_with_stdin(
        &[
            "api",
            "/applications/a1/envs/bulk",
            "-X",
            "PATCH",
            "--input",
            "-",
            "--context",
            "second",
        ],
        &[],
        input,
    );
    let (head, sent) = server.join().unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(head[0], "PATCH /api/v1/applications/a1/envs/bulk HTTP/1.1");
    assert_eq!(sent, input);
    // An empty answer prints nothing.
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
}

#[test]
fn delete_sends_no_body() {
    let (url, server) = serve_body(response("200 OK", br#"{"message":"Deleted."}"#));
    let f = Fixture::new(&url);
    let out = f.run(&[
        "api",
        "/applications/a1",
        "-X",
        "delete",
        "--context",
        "second",
    ]);
    let (head, sent) = server.join().unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(head[0], "DELETE /api/v1/applications/a1 HTTP/1.1");
    assert_eq!(header(&head, "content-type"), None);
    assert_eq!(sent, "");
}

#[test]
fn bad_requests_fail_before_the_network() {
    // The context points at a closed port: any request would be a network
    // error (6), not the usage (2) or config (3) error expected here.
    let f = Fixture::new("http://127.0.0.1:1");
    for (args, code) in [
        (&["api", "https://evil.example/servers"][..], 2),
        (&["api", "/servers/../health"], 2),
        (&["api", "/servers", "-F", "novalue"], 2),
        (&["api", "/servers", "-X", "GET", "-F", "a=1"], 2),
        (&["api", "/servers", "-X", "DELETE", "-f", "a=1"], 2),
        (&["api", "/servers", "--input", "-", "-F", "a=1"], 2),
        (
            &[
                "api",
                "/servers",
                "--input",
                "missing.json",
                "--context",
                "second",
            ],
            3,
        ),
    ] {
        let out = f.run(args);
        assert_eq!(out.status.code(), Some(code), "{args:?}: {:?}", out.stderr);
        assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    }
    let out = f.run_with_stdin(
        &[
            "api",
            "/projects",
            "--input",
            "-",
            "--context",
            "second",
            "--format",
            "json",
        ],
        &[],
        "{not json",
    );
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(json_error(&out).1, "The body in stdin isn't valid JSON.");
}

#[test]
fn validation_errors_name_the_field() {
    let body =
        br#"{"message":"Validation failed.","errors":{"name":["The name field is required."]}}"#;
    let (url, server) = serve_body(response("422 Unprocessable Content", body));
    let f = Fixture::new(&url);
    let out = f.run(&[
        "api",
        "/projects",
        "-F",
        "x=1",
        "--context",
        "second",
        "--format",
        "json",
    ]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["error"]["kind"], "api");
    assert_eq!(error["error"]["hint"], "The name field is required.");
}

/// Secrets in the answer are hidden unless `-s`; an answer with nothing to
/// hide stays byte for byte as sent (key order, number format).
#[test]
fn secrets_in_the_answer_are_hidden() {
    let body = r#"{"z":1,"password":"P","nested":{"apiKey":"K"},"n":1e5}"#;
    for (extra, expected) in [
        (
            &[][..],
            r#"{"n":100000.0,"nested":{"apiKey":"********"},"password":"********","z":1}"#,
        ),
        (&["-s"], body),
    ] {
        let (url, server) = serve_body(response("200 OK", body.as_bytes()));
        let mut args = vec!["api", "/x", "--context", "second"];
        args.extend(extra);
        let out = Fixture::new(&url).run(&args);
        server.join().unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim_end(),
            expected,
            "{extra:?}"
        );
    }
    let plain = r#"{"z":1,"a":1e5}"#;
    let (url, server) = serve_body(response("200 OK", plain.as_bytes()));
    let out = Fixture::new(&url).run(&["api", "/x", "--context", "second"]);
    server.join().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("{plain}\n"));
}

/// A request without a body sends `Content-Length: 0`, not an empty
/// chunked body that a server may leave unread.
#[test]
fn requests_without_a_body_send_a_length() {
    for (args, line) in [
        (
            &["app", "restart", "a1"][..],
            "POST /api/v1/applications/a1/restart HTTP/1.1",
        ),
        (&["api", "/x", "-X", "DELETE"], "DELETE /api/v1/x HTTP/1.1"),
        (&["api", "/x"], "GET /api/v1/x HTTP/1.1"),
    ] {
        let (url, server) = serve_body(response("200 OK", b"{}"));
        let mut args = args.to_vec();
        args.extend(["--context", "second"]);
        let out = Fixture::new(&url).run(&args);
        let (head, _) = server.join().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(head[0], line);
        assert_eq!(header(&head, "transfer-encoding"), None, "{args:?}");
        let expected = if line.starts_with("GET") {
            None
        } else {
            Some("0")
        };
        assert_eq!(header(&head, "content-length"), expected, "{args:?}");
    }
}
