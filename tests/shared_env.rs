mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};

fn call(args: &[&str], stdin: &str, body: &str) -> (std::process::Output, String, String) {
    let (url, server) = serve_body(response("200 OK", body.as_bytes()));
    let f = Fixture::new(&url);
    let mut args = args.to_vec();
    args.extend(["--context", "second"]);
    let out = f.run_with_stdin(&args, &[], stdin);
    let (head, sent) = server.join().unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out, head[0].trim_end_matches(" HTTP/1.1").to_owned(), sent)
}

#[test]
fn every_scope_has_its_path() {
    let list = r#"[{"id":3,"key":"API_URL","value":"secret","comment":null}]"#;
    for (args, path) in [
        (&["shared-env", "team", "list"][..], "/api/v1/team/envs"),
        (
            &["shared-envs", "project", "list", "p1"],
            "/api/v1/projects/p1/envs",
        ),
        (
            &["sharedenv", "environment", "list", "p1", "eu west"],
            "/api/v1/projects/p1/environments/eu%20west/envs",
        ),
        (
            &["shared-env", "server", "list", "s1"],
            "/api/v1/servers/s1/envs",
        ),
    ] {
        let (out, line, _) = call(args, "", list);
        assert_eq!(line, format!("GET {path}"), "{args:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "ID\tKEY\tVALUE\tCOMMENT\n3\tAPI_URL\t********\t\n"
        );
    }
}

#[test]
fn create_update_delete() {
    let (_, line, sent) = call(
        &[
            "shared-env",
            "project",
            "create",
            "p1",
            "--key",
            "DB_URL",
            "--value",
            "-",
            "--shown-once",
        ],
        "postgres://x\n",
        "{}",
    );
    assert_eq!(line, "POST /api/v1/projects/p1/envs");
    assert_eq!(
        serde_json::from_str::<Value>(&sent).unwrap(),
        json!({"key": "DB_URL", "value": "postgres://x", "is_shown_once": true})
    );
    let (_, line, sent) = call(
        &["shared-env", "team", "update", "3", "--comment", "Shared"],
        "",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/team/envs/3");
    assert_eq!(sent, r#"{"comment":"Shared"}"#);
    let (_, line, _) = call(
        &["shared-env", "server", "delete", "s1", "3", "--yes"],
        "",
        "{}",
    );
    assert_eq!(line, "DELETE /api/v1/servers/s1/envs/3");

    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &["shared-env", "team", "create", "--context", "second"][..],
        &["shared-env", "team", "update", "3", "--context", "second"],
        &["shared-env", "team", "delete", "3", "--context", "second"],
        &[
            "shared-env",
            "project",
            "list",
            "../x",
            "--context",
            "second",
        ],
    ] {
        let code = f.run(args).status.code();
        assert!(matches!(code, Some(2 | 3)), "{args:?}: {code:?}");
    }
}

#[test]
fn answers_to_changes_hide_values() {
    let answer = r#"{"id":3,"key":"API_URL","value":"secret","real_value":"secret"}"#;
    for args in [
        &[
            "shared-env",
            "team",
            "create",
            "--key",
            "API_URL",
            "--value",
            "x",
            "--format",
            "json",
        ][..],
        &[
            "shared-env",
            "team",
            "update",
            "3",
            "--value",
            "x",
            "--format",
            "json",
        ],
    ] {
        let (out, _, _) = call(args, "", answer);
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["value"], "********", "{args:?}");
        assert_eq!(value["real_value"], "********", "{args:?}");
    }
}

/// A value from stdin loses only its last line end (also `\r\n`), and
/// stdin longer than 1 MB is an error, not a value cut short.
#[test]
fn stdin_values_keep_their_content() {
    let (_, _, sent) = call(
        &["shared-env", "team", "create", "--key", "K", "--value", "-"],
        "a\r\nb\r\n",
        "{}",
    );
    let body: Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(body["value"], "a\r\nb");

    let f = Fixture::new("http://127.0.0.1:1");
    let big = "x".repeat((1 << 20) + 1);
    let out = f.run_with_stdin(
        &[
            "shared-env",
            "team",
            "create",
            "--key",
            "K",
            "--value",
            "-",
            "--context",
            "second",
        ],
        &[],
        &big,
    );
    assert_eq!(out.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Stdin has more than 1024 KB"));
}
