mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};
use std::process::Output;

fn call(args: &[&str], status: &str, body: &str) -> (Output, String, String) {
    let (url, server) = serve_body(response(status, body.as_bytes()));
    let f = Fixture::new(&url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run(&args);
    let (head, sent) = server.join().unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out, head[0].trim_end_matches(" HTTP/1.1").to_owned(), sent)
}

#[test]
fn secret_manager() {
    let (_, line, _) = call(
        &["app", "secret-manager", "get", "a1"],
        "200 OK",
        r#"{"linked":true,"provider":"vault"}"#,
    );
    assert_eq!(line, "GET /api/v1/applications/a1/secret-manager");
    let (out, line, sent) = call(
        &[
            "app",
            "secret-manager",
            "set",
            "a1",
            "--integration-token",
            "t1",
            "--settings",
            r#"{"mount":"secret","path":"apps/web"}"#,
        ],
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/applications/a1/secret-manager");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"integration_token_uuid": "t1", "settings": {"mount": "secret", "path": "apps/web"}})
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Linked the secret manager.\n"
    );
    let (out, line, _) = call(
        &["app", "secret-manager", "keys", "a1"],
        "200 OK",
        r#"{"keys":["DB_URL","API_KEY"]}"#,
    );
    assert_eq!(line, "GET /api/v1/applications/a1/secret-manager/keys");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "DB_URL\nAPI_KEY\n");
    let (_, line, sent) = call(
        &["app", "secret-manager", "reference", "a1", "DB_URL"],
        "201 Created",
        "{}",
    );
    assert_eq!(
        line,
        "POST /api/v1/applications/a1/secret-manager/references"
    );
    assert_eq!(sent, r#"{"key":"DB_URL"}"#);
    let (_, line, _) = call(
        &["app", "secret-manager", "import", "a1"],
        "200 OK",
        r#"{"imported":["A"],"skipped":[]}"#,
    );
    assert_eq!(line, "POST /api/v1/applications/a1/secret-manager/import");
    let (_, line, _) = call(
        &["app", "secret-manager", "unlink", "a1", "--yes"],
        "200 OK",
        "{}",
    );
    assert_eq!(line, "DELETE /api/v1/applications/a1/secret-manager");

    let f = Fixture::new("http://127.0.0.1:1");
    let out = f.run(&[
        "app",
        "secret-manager",
        "unset",
        "a1",
        "--context",
        "second",
    ]);
    assert_eq!(out.status.code(), Some(2));
    let out = f.run(&[
        "app",
        "secret-manager",
        "set",
        "a1",
        "--integration-token",
        "t1",
        "--settings",
        "[]",
        "--context",
        "second",
    ]);
    assert_eq!(out.status.code(), Some(3));
}
