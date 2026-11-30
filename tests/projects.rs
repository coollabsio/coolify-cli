mod common;

use common::{Fixture, json_error, response, serve};
use serde_json::Value;

#[test]
fn project_list_contract() {
    let ok = r#"[{"id":1,"uuid":"u","name":"test","description":null}]"#;
    for (status, body, code, kind) in [
        ("200 OK", ok, 0, ""),
        ("401 Unauthorized", "second-secret", 4, "auth"),
        ("404 Not Found", "second-secret", 5, "not_found"),
        ("302 Found", "second-secret", 1, "api"),
        ("500 Internal Server Error", "second-secret", 1, "api"),
        ("200 OK", "{}", 1, "api"),
        ("200 OK", r#"[{"uuid":"second-secret"}]"#, 1, "api"),
    ] {
        let (url, server) = serve(response(status, body.as_bytes()));
        let f = Fixture::new(&url);
        let out = f.run(&["project", "list", "--context", "second", "--format", "json"]);
        let head = server.join().unwrap();
        assert_eq!(head[0], "GET /api/v1/projects HTTP/1.1");
        assert!(
            head.iter()
                .any(|h| h.eq_ignore_ascii_case("authorization: Bearer second-secret"))
        );
        let agent = format!("user-agent: coolify-cli/{}", env!("CARGO_PKG_VERSION"));
        assert!(head.iter().any(|h| h.eq_ignore_ascii_case(&agent)));
        if code == 0 {
            assert!(out.status.success(), "{:?}", out.stderr);
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stdout).unwrap(),
                serde_json::from_str::<Value>(body).unwrap()
            );
            continue;
        }
        assert_eq!(out.status.code(), Some(code), "{status} {body}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "");
        let (error_kind, message) = json_error(&out);
        assert_eq!(error_kind, kind);
        assert!(!message.contains("secret"), "{message}");
        // The status code stays in the copy, except for the plain 401 message.
        if status != "200 OK" && code != 4 {
            assert!(message.contains(&status[..3]), "{message}");
        }
    }
}

#[test]
fn project_table_escapes_control_characters() {
    let body = r#"[{"uuid":"u","name":"a\tb","description":"line\nnext"}]"#;
    let (url, server) = serve(response("200 OK", body.as_bytes()));
    let f = Fixture::new(&url);
    let out = f.run(&["project", "list", "--context", "second"]);
    server.join().unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "UUID\tNAME\tDESCRIPTION\nu\ta\\tb\tline\\nnext\n"
    );
}

#[test]
fn oversized_response_is_rejected() {
    let body = vec![b' '; 16 * 1024 * 1024 + 1];
    let (url, server) = serve(response("200 OK", &body));
    let f = Fixture::new(&url);
    let out = f.run(&[
        "project",
        "list",
        "--context",
        "second",
        "--format",
        "json",
        "--verbose",
    ]);
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("couldn't read")
    );
    assert!(
        error["error"]["cause"]
            .as_str()
            .unwrap()
            .contains("larger than")
    );
}

#[test]
fn unreachable_instance_is_a_network_error() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let f = Fixture::new(&format!("http://127.0.0.1:{port}"));
    let out = f.run(&["project", "list", "--context", "second", "--format", "json"]);
    assert_eq!(out.status.code(), Some(6));
    let (kind, message) = json_error(&out);
    assert_eq!(kind, "network");
    assert!(
        message.ends_with("is there but not answering. is Coolify running?"),
        "{message}"
    );
    // The raw cause appears only with --verbose.
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert!(error["error"].get("cause").is_none());
}

#[test]
fn remote_http_is_rejected_before_sending_credentials() {
    let f = Fixture::new("http://example.invalid");
    assert!(f.run(&["context", "use", "second"]).status.success());
    let out = f.run(&["project", "list"]);
    assert_eq!(out.status.code(), Some(3));
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("plain http only works for localhost")
    );
}

#[test]
fn missing_token_is_rejected() {
    let f = Fixture::new("https://two.invalid");
    let mut doc = f.read();
    doc["instances"][1].as_object_mut().unwrap().remove("token");
    f.write(&doc);
    let out = f.run(&["project", "list", "--context", "second", "--format", "json"]);
    assert_eq!(out.status.code(), Some(3));
    assert!(json_error(&out).1.contains("token"));
}

#[test]
fn environment_selects_the_instance() {
    let body = r#"[{"uuid":"u","name":"from-env","description":null}]"#;
    let (url, server) = serve(response("200 OK", body.as_bytes()));
    let f = Fixture::new("https://two.invalid");
    // Without a config file, the environment alone is enough.
    std::fs::remove_file(&f.path).unwrap();
    let out = f.run_with_env(
        &["project", "list", "--format", "json"],
        &[("COOLIFY_URL", &url), ("COOLIFY_TOKEN", "env-secret")],
    );
    let head = server.join().unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    assert!(
        head.iter()
            .any(|h| h.eq_ignore_ascii_case("authorization: Bearer env-secret"))
    );
    assert!(String::from_utf8(out.stdout).unwrap().contains("from-env"));
}

#[test]
fn context_flag_wins_over_environment() {
    let (url, server) = serve(response("200 OK", b"[]"));
    let f = Fixture::new(&url);
    let out = f.run_with_env(
        &["project", "list", "--context", "second", "--format", "json"],
        &[
            ("COOLIFY_URL", "https://env.invalid"),
            ("COOLIFY_TOKEN", "env-secret"),
        ],
    );
    let head = server.join().unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    assert!(
        head.iter()
            .any(|h| h.eq_ignore_ascii_case("authorization: Bearer second-secret"))
    );
}

#[test]
fn partial_or_unsafe_environment_is_rejected() {
    let f = Fixture::new("https://two.invalid");
    for vars in [
        &[("COOLIFY_URL", "https://env.invalid")][..],
        &[("COOLIFY_TOKEN", "env-secret")],
        &[
            ("COOLIFY_URL", "http://env.invalid"),
            ("COOLIFY_TOKEN", "env-secret"),
        ],
        &[
            ("COOLIFY_URL", "https://user@env.invalid"),
            ("COOLIFY_TOKEN", "env-secret"),
        ],
    ] {
        let out = f.run_with_env(&["project", "list", "--format", "json"], vars);
        assert_eq!(out.status.code(), Some(3), "{vars:?}");
        assert!(!json_error(&out).1.contains("secret"));
    }
}

#[test]
fn errors_carry_a_next_step() {
    let (url, server) = serve(response("401 Unauthorized", b""));
    let f = Fixture::new(&url);
    let out = f.run(&["project", "list", "--context", "second", "--format", "json"]);
    server.join().unwrap();
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert!(
        error["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("Keys & Tokens")
    );
    let f = Fixture::new("http://example.invalid");
    let out = f.run(&["project", "list", "--context", "second"]);
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(
        text.starts_with("error: plain http only works for localhost."),
        "{text}"
    );
    assert!(text.contains("\nhint: use an https:// address"), "{text}");
}
