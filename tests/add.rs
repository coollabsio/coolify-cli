mod common;

use common::{Fixture, coolify_routes, json_error, response, serve_routes};
use serde_json::Value;
use std::fs;

fn fresh() -> Fixture {
    let f = Fixture::new("https://two.invalid");
    fs::remove_dir_all(f.path.parent().unwrap()).unwrap();
    f
}

#[test]
fn first_context_is_created_private_and_default() {
    let (url, server) = serve_routes(coolify_routes(), 3);
    let f = fresh();
    let out = f.run_with_env(
        &["context", "add", "prod", "--url", &url, "--format", "json"],
        &[("COOLIFY_TOKEN", "env-secret")],
    );
    let heads = server.join().unwrap();
    assert!(out.status.success(), "{:?}", out.stderr);
    // The health check needs no token and must not get one.
    assert_eq!(heads[0][0], "GET /api/health HTTP/1.1");
    assert!(
        !heads[0]
            .iter()
            .any(|h| h.to_ascii_lowercase().starts_with("authorization"))
    );
    assert_eq!(heads[1][0], "GET /api/v1/version HTTP/1.1");
    assert!(
        heads[1]
            .iter()
            .any(|h| h.eq_ignore_ascii_case("authorization: Bearer env-secret"))
    );
    assert_eq!(heads[2][0], "GET /api/v1/teams/current HTTP/1.1");
    let rows: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rows[0]["name"], "prod");
    assert_eq!(rows[0]["default"], true);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("secret"));
    let doc = f.read();
    assert_eq!(doc["instances"][0]["token"], "env-secret");
    // The URL is saved without the trailing slash.
    assert_eq!(doc["instances"][0]["fqdn"], url.trim_end_matches('/'));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&f.path), 0o600);
        assert_eq!(mode(f.path.parent().unwrap()), 0o700);
    }
}

#[test]
fn token_from_stdin_and_default_flag() {
    let f = Fixture::new("https://two.invalid");
    let add = |name: &str, extra: &[&str]| {
        let mut args = vec![
            "context",
            "add",
            name,
            "--url",
            "https://three.invalid",
            "--token-stdin",
            "--no-verify",
        ];
        args.extend_from_slice(extra);
        f.run_with_stdin(&args, &[], "  stdin-secret\n")
    };
    let out = add("third", &[]);
    assert!(out.status.success(), "{:?}", out.stderr);
    let doc = f.read();
    assert_eq!(doc["instances"][2]["token"], "stdin-secret");
    // The existing default stays.
    assert_eq!(doc["instances"][0]["default"], true);
    assert!(doc["instances"][2].get("default").is_none());
    assert_eq!(doc["future"], serde_json::json!([1, 2]));

    let out = add("fourth", &["--default"]);
    assert!(out.status.success(), "{:?}", out.stderr);
    let doc = f.read();
    assert!(doc["instances"][0].get("default").is_none());
    assert_eq!(doc["instances"][3]["default"], true);
}

#[test]
fn invalid_input_changes_nothing() {
    let f = Fixture::new("https://two.invalid");
    let before = fs::read(&f.path).unwrap();
    let token = [("COOLIFY_TOKEN", "env-secret")];
    for (args, code) in [
        (
            &[
                "context",
                "add",
                "first",
                "--url",
                "https://x.invalid",
                "--no-verify",
            ][..],
            3,
        ),
        (
            &[
                "context",
                "add",
                "new",
                "--url",
                "http://x.invalid",
                "--no-verify",
            ],
            3,
        ),
        (
            &[
                "context",
                "add",
                "new",
                "--url",
                "https://u@x.invalid",
                "--no-verify",
            ],
            3,
        ),
        (
            &[
                "context",
                "add",
                " ",
                "--url",
                "https://x.invalid",
                "--no-verify",
            ],
            3,
        ),
    ] {
        let mut args = args.to_vec();
        args.extend(["--format", "json"]);
        let out = f.run_with_env(&args, &token);
        assert_eq!(out.status.code(), Some(code), "{args:?}");
        assert!(!json_error(&out).1.contains("secret"));
    }
    assert_eq!(fs::read(&f.path).unwrap(), before);
}

#[test]
fn rejected_token_is_not_saved() {
    let (url, server) = serve_routes(
        vec![
            ("/api/health", response("200 OK", b"OK")),
            ("/api/v1/version", response("401 Unauthorized", b"")),
        ],
        2,
    );
    let f = Fixture::new("https://two.invalid");
    let before = fs::read(&f.path).unwrap();
    let out = f.run_with_env(
        &["context", "add", "new", "--url", &url, "--format", "json"],
        &[("COOLIFY_TOKEN", "bad-secret")],
    );
    server.join().unwrap();
    assert_eq!(out.status.code(), Some(4));
    assert_eq!(json_error(&out).0, "auth");
    assert_eq!(fs::read(&f.path).unwrap(), before);
}

#[test]
fn missing_values_are_usage_errors_without_a_terminal() {
    let f = Fixture::new("https://two.invalid");
    for (args, vars) in [
        (
            &["context", "add", "--url", "https://x.invalid"][..],
            &[("COOLIFY_TOKEN", "t")][..],
        ),
        (&["context", "add", "new"], &[("COOLIFY_TOKEN", "t")]),
        (
            &["context", "add", "new", "--url", "https://x.invalid"],
            &[],
        ),
        (&["context", "use"], &[]),
    ] {
        let out = f.run_with_env(args, vars);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(stderr.contains("when it cannot ask"), "{stderr}");
    }
}

#[test]
fn missing_config_points_to_context_add() {
    let f = fresh();
    let out = f.run(&["context", "list", "--format", "json"]);
    assert_eq!(out.status.code(), Some(3));
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(
        error["error"]["hint"],
        "Add a context with: coolify context add"
    );
}
