//! `app exec` and `server exec` (Coolify v4.8).
mod common;

use common::{Fixture, response, serve_body};
use serde_json::{Value, json};

/// `--context` before the command, where it goes for `exec`: after the
/// command it would be a word of the command.
fn exchange(
    args: &[&str],
    _stdin: &str,
    status: &str,
    body: &str,
) -> (std::process::Output, String, String) {
    let (url, server) = serve_body(response(status, body.as_bytes()));
    let f = Fixture::new(&url);
    let mut line = vec!["--context", "second"];
    line.extend(args);
    let out = f.run(&line);
    let (head, sent) = server.join().unwrap();
    (out, head[0].clone(), sent)
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn the_output_and_the_exit_code_are_the_commands() {
    let answer = json!({"exit_code":3,"stdout":"one\n\u{1b}[31mtwo","stderr":"bad thing"});
    let (out, line, body) = exchange(
        &[
            "app",
            "exec",
            "a1",
            "--container",
            "web-1",
            "--pr",
            "7",
            "--timeout",
            "5",
            "--",
            "ls",
            "-la",
            "/app",
        ],
        "",
        "200 OK",
        &answer.to_string(),
    );
    assert_eq!(line, "POST /api/v1/applications/a1/exec HTTP/1.1");
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        body,
        json!({"container":"web-1","pull_request_id":7,"command":"ls -la /app","timeout":5})
    );
    assert_eq!(out.status.code(), Some(3), "{}", stderr(&out));
    // Escape sequences from the server don't reach the terminal.
    assert_eq!(stdout(&out), "one\ntwo\n");
    assert_eq!(stderr(&out), "bad thing\n");
}

#[test]
fn json_is_the_answer_and_success_is_zero() {
    let answer = r#"{"exit_code":0,"stdout":"ok","stderr":""}"#;
    let (out, line, body) = exchange(
        &[
            "server",
            "exec",
            "s1",
            "--format",
            "json",
            "df -h | head -n 2",
        ],
        "",
        "200 OK",
        answer,
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(line, "POST /api/v1/servers/s1/exec HTTP/1.1");
    assert_eq!(body, r#"{"command":"df -h | head -n 2"}"#);
    let value: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value["stdout"], "ok");

    // JSON with a failed command: the answer, and its exit code.
    let failed = r#"{"exit_code":124,"stdout":"","stderr":"Command timed out after 10 seconds."}"#;
    let (out, _, _) = exchange(
        &["server", "exec", "s1", "--format", "json", "sleep", "20"],
        "",
        "200 OK",
        failed,
    );
    assert_eq!(out.status.code(), Some(124));
    assert!(stdout(&out).contains("timed out"));
}

/// Coolify answers 422 with the running containers when it can't choose.
#[test]
fn more_than_one_container_lists_them() {
    let answer = r#"{"message":"Multiple running containers found. Specify a container.",
        "containers":[{"server_uuid":"s1","container":"web-1"},{"server_uuid":"s1","container":"worker-1"}]}"#;
    let (out, _, _) = exchange(
        &["app", "exec", "a1", "uptime"],
        "",
        "422 Unprocessable Entity",
        answer,
    );
    assert_eq!(out.status.code(), Some(1));
    let text = stderr(&out);
    assert!(
        text.contains("web-1 (server s1), worker-1 (server s1)"),
        "{text}"
    );
    assert!(text.contains("--container"), "{text}");
}

#[test]
fn a_command_and_a_short_timeout_are_needed() {
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &["app", "exec", "a1"][..],
        &["server", "exec", "s1", "--timeout", "11", "ls"],
        &["server", "exec", "s1", "--timeout", "0", "ls"],
    ] {
        let out = f.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}
