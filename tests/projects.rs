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
        ("200 OK", r#""second-secret""#, 1, "api"),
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
            .starts_with("Couldn't read")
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
    // Port 1 is never open: a free port from the system could be taken
    // again by another test before the CLI connects.
    let port = 1;
    let f = Fixture::new(&format!("http://127.0.0.1:{port}"));
    let out = f.run(&["project", "list", "--context", "second", "--format", "json"]);
    assert_eq!(out.status.code(), Some(6));
    let (kind, message) = json_error(&out);
    assert_eq!(kind, "network");
    assert!(
        message.ends_with("is there but not answering. Is Coolify running?"),
        "{message}"
    );
    // The raw cause appears only with --verbose, or --debug as in v1.
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert!(error["error"].get("cause").is_none());
    for flag in ["--verbose", "--debug"] {
        let out = f.run(&[
            "project",
            "list",
            "--context",
            "second",
            "--format",
            "json",
            flag,
        ]);
        let error: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert!(error["error"]["cause"].is_string(), "{flag}");
    }
}

#[test]
fn remote_http_needs_an_explicit_choice() {
    let f = Fixture::new("https://two.invalid");
    let env = [
        ("COOLIFY_URL", "http://example.invalid"),
        ("COOLIFY_TOKEN", "secret"),
    ];
    // Without --insecure, the CLI stops before it sends the token.
    let out = f.run_with_env(&["project", "list", "--format", "json"], &env);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(
        json_error(&out).1,
        "Plain HTTP only works for localhost without --insecure."
    );
    // With it, the request goes out (and fails: the host does not exist).
    let out = f.run_with_env(&["project", "list", "--insecure", "--format", "json"], &env);
    assert_eq!(out.status.code(), Some(6));
}

#[test]
fn a_saved_http_address_is_used() {
    // `context add` saves a remote http:// address only with --insecure, so
    // the saved address is the choice.
    let f = Fixture::new("http://example.invalid");
    let out = f.run(&["project", "list", "--context", "second", "--format", "json"]);
    assert_eq!(out.status.code(), Some(6));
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
    let out = f.run_with_env(
        &["project", "list"],
        &[
            ("COOLIFY_URL", "http://example.invalid"),
            ("COOLIFY_TOKEN", "secret"),
        ],
    );
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(
        text.starts_with("Plain HTTP only works for localhost without --insecure."),
        "{text}"
    );
    assert!(text.contains("\nhint: Use an https:// address"), "{text}");
}

fn call(args: &[&str], status: &str, body: &str) -> (std::process::Output, String, String) {
    let (out, line, sent) = common::exchange(args, "", status, body);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (out, line.trim_end_matches(" HTTP/1.1").to_owned(), sent)
}

#[test]
fn project_changes() {
    let (out, line, sent) = call(
        &[
            "project",
            "create",
            "--name",
            "shop",
            "--description",
            "Web shop",
        ],
        "201 Created",
        r#"{"uuid":"p9"}"#,
    );
    assert_eq!(line, "POST /api/v1/projects");
    assert_eq!(sent, r#"{"description":"Web shop","name":"shop"}"#);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Created project shop.\np9\n"
    );
    let (_, line, _) = call(
        &["projects", "get", "p9"],
        "200 OK",
        r#"{"uuid":"p9","name":"shop"}"#,
    );
    assert_eq!(line, "GET /api/v1/projects/p9");
    let (_, line, sent) = call(
        &["project", "update", "p9", "--name", "store"],
        "200 OK",
        "{}",
    );
    assert_eq!(line, "PATCH /api/v1/projects/p9");
    assert_eq!(sent, r#"{"name":"store"}"#);
    let f = Fixture::new("http://127.0.0.1:1");
    for args in [
        &["project", "update", "p9", "--context", "second"][..],
        &["project", "delete", "p9", "--context", "second"],
        &[
            "project",
            "env",
            "delete",
            "p9",
            "staging",
            "--context",
            "second",
        ],
    ] {
        assert_eq!(f.run(args).status.code(), Some(2), "{args:?}");
    }
    let (_, line, _) = call(&["project", "delete", "p9", "-f"], "200 OK", "{}");
    assert_eq!(line, "DELETE /api/v1/projects/p9");
}

#[test]
fn environments() {
    // The answer of a real Coolify 4.7.9: only `id`, `uuid`, and `name`.
    let envs = r#"[{"id":4,"uuid":"pelpxiqkpz17lvdnpccu2m1v","name":"production"}]"#;
    let (out, line, _) = call(&["project", "environments", "list", "p1"], "200 OK", envs);
    assert_eq!(line, "GET /api/v1/projects/p1/environments");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "NAME\tUUID\nproduction\tpelpxiqkpz17lvdnpccu2m1v\n"
    );
    let (_, line, _) = call(
        &["project", "env", "get", "p1", "eu west"],
        "200 OK",
        &envs[1..envs.len() - 1],
    );
    assert_eq!(line, "GET /api/v1/projects/p1/eu%20west");
    let (_, line, sent) = call(
        &[
            "project",
            "environment",
            "create",
            "p1",
            "--name",
            "staging",
        ],
        "201 Created",
        r#"{"uuid":"e2"}"#,
    );
    assert_eq!(line, "POST /api/v1/projects/p1/environments");
    assert_eq!(sent, r#"{"name":"staging"}"#);
    for args in [
        &[
            "project",
            "env",
            "update",
            "p1",
            "staging",
            "--description",
            "Test",
        ][..],
        &[
            "project",
            "update-environment",
            "p1",
            "staging",
            "--description",
            "Test",
        ],
    ] {
        let (_, line, sent) = call(args, "200 OK", "{}");
        assert_eq!(line, "PATCH /api/v1/projects/p1/environments/staging");
        assert_eq!(sent, r#"{"description":"Test"}"#);
    }
    let (_, line, _) = call(
        &["project", "env", "delete", "p1", "staging", "--yes"],
        "200 OK",
        "{}",
    );
    assert_eq!(line, "DELETE /api/v1/projects/p1/environments/staging");
}

/// A 404 for one resource says where to find its UUID; a list doesn't. A
/// UUID in the current format is never looked up as a name, so the 404 is
/// the only answer (`names.rs` has the names).
#[test]
fn not_found_says_where_the_uuids_are() {
    let body = br#"{"message":"Project not found."}"#;
    let uuid = "x1x1x1x1x1x1x1x1x1x1x1x1";
    for (args, hint) in [
        (&["project", "get", uuid][..], Some("coolify project list")),
        (&["app", "env", "list", uuid], Some("coolify app list")),
        (&["project", "list"], None),
        (&["deploy", "get", "d1"], None),
    ] {
        let (url, server) = serve(response("404 Not Found", body));
        let f = Fixture::new(&url);
        let mut args = args.to_vec();
        args.extend(["--context", "second"]);
        let out = f.run(&args);
        server.join().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(5), "{args:?}: {said}");
        match hint {
            Some(hint) => assert!(
                said.contains(&format!("Find the UUID with: {hint}")),
                "{said}"
            ),
            None => assert!(!said.contains("Find the UUID"), "{said}"),
        }
    }
}
