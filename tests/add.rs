mod common;

use common::{Fixture, coolify_routes, json_error, response, serve_routes};
use serde_json::Value;
use std::fs;

fn fresh() -> Fixture {
    let f = Fixture::new("https://two.invalid");
    fs::remove_dir_all(f.path.parent().unwrap()).unwrap();
    f
}

fn add<'a>(url: &'a str, name: &'a str) -> Vec<&'a str> {
    vec!["context", "add", "--url", url, "--name", name]
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn first_context_is_created_private_and_active() {
    let (url, server) = serve_routes(coolify_routes(), 3);
    let f = fresh();
    let mut args = add(&url, "prod");
    args.extend(["--token", "flag-secret", "--format", "json"]);
    let out = f.run(&args);
    let heads = server.join().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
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
            .any(|h| h.eq_ignore_ascii_case("authorization: Bearer flag-secret"))
    );
    assert_eq!(heads[2][0], "GET /api/v1/teams/current HTTP/1.1");
    let rows: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rows[0]["name"], "prod");
    assert_eq!(rows[0]["default"], true);
    assert!(!text(&out.stdout).contains("secret"));
    let doc = f.read();
    assert_eq!(doc["instances"][0]["token"], "flag-secret");
    assert_eq!(doc["instances"][0]["fqdn"], url);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&f.path), 0o600);
        assert_eq!(mode(f.path.parent().unwrap()), 0o700);
    }
}

#[test]
fn plain_output_is_one_line() {
    let (url, server) = serve_routes(coolify_routes(), 3);
    let f = Fixture::new("https://two.invalid");
    let mut args = add(&url, "prod");
    args.extend(["--token", "flag-secret"]);
    let out = f.run(&args);
    server.join().unwrap();
    assert_eq!(text(&out.stderr), "");
    assert_eq!(
        text(&out.stdout),
        "Context prod added (Coolify 4.7.10, Root Team)\n"
    );
}

#[test]
fn token_from_stdin_and_the_new_context_is_active() {
    let (url, server) = serve_routes(coolify_routes(), 3);
    let f = Fixture::new("https://two.invalid");
    let mut args = add(&url, "third");
    args.extend(["--token", "-"]);
    let out = f.run_with_stdin(&args, &[], "  stdin-secret\n");
    server.join().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let doc = f.read();
    assert_eq!(doc["instances"][2]["token"], "stdin-secret");
    assert_eq!(doc["instances"][2]["default"], true);
    assert!(doc["instances"][0].get("default").is_none());
    assert_eq!(doc["future"], serde_json::json!([1, 2]));
}

#[test]
fn a_scoped_token_has_no_team() {
    let mut routes = coolify_routes();
    routes[2] = (
        "/api/v1/teams/current",
        response(
            "403 Forbidden",
            br#"{"message":"This API token is limited to selected projects, environments, or resources, so it cannot use this endpoint."}"#,
        ),
    );
    let (url, server) = serve_routes(routes, 3);
    let f = Fixture::new("https://two.invalid");
    let mut args = add(&url, "scoped");
    args.extend(["--token", "t"]);
    let out = f.run(&args);
    server.join().unwrap();
    assert_eq!(text(&out.stdout), "Context scoped added (Coolify 4.7.10)\n");
}

#[test]
fn failures_are_explained_and_nothing_is_saved() {
    let health = || ("/api/health", response("200 OK", b"OK"));
    for (routes, count, code, stderr) in [
        (
            vec![("/api/health", response("404 Not Found", b"<html>"))],
            1,
            1,
            "That's a website, but not Coolify.\nhint: Check the address of your Coolify dashboard.\n",
        ),
        (
            vec![
                health(),
                ("/api/v1/version", response("401 Unauthorized", b"")),
            ],
            2,
            4,
            "That token didn't work.\nhint: Create a new one in Coolify under Keys & Tokens.\n",
        ),
        (
            vec![
                health(),
                (
                    "/api/v1/version",
                    response(
                        "403 Forbidden",
                        br#"{"message":"Missing required permissions: read"}"#,
                    ),
                ),
            ],
            2,
            4,
            "That token is missing the read permission.\nhint: Create a token with that permission in Coolify under Keys & Tokens.\n",
        ),
        (
            vec![(
                "/api/health",
                response(
                    "503 Service Unavailable",
                    b"Database migrations are running.",
                ),
            )],
            1,
            1,
            "Coolify on 127.0.0.1",
        ),
    ] {
        let (url, server) = serve_routes(routes, count);
        let f = Fixture::new("https://two.invalid");
        let before = fs::read(&f.path).unwrap();
        let mut args = add(&url, "new");
        args.extend(["--token", "bad-secret"]);
        let out = f.run(&args);
        server.join().unwrap();
        assert_eq!(out.status.code(), Some(code), "{stderr}");
        assert_eq!(text(&out.stdout), "");
        let got = text(&out.stderr);
        assert!(got.starts_with(stderr), "{got}");
        assert!(!got.contains("secret"));
        assert_eq!(fs::read(&f.path).unwrap(), before);
    }
}

#[test]
fn verbose_shows_the_cause() {
    let (url, server) = serve_routes(
        vec![
            ("/api/health", response("200 OK", b"OK")),
            ("/api/v1/version", response("401 Unauthorized", b"")),
        ],
        2,
    );
    let f = Fixture::new("https://two.invalid");
    let mut args = add(&url, "new");
    args.extend(["--token", "t", "--verbose"]);
    let out = f.run(&args);
    server.join().unwrap();
    assert!(text(&out.stderr).ends_with("\ncause: HTTP 401\n"));
}

#[test]
fn invalid_input_fails_before_the_network() {
    let f = Fixture::new("https://two.invalid");
    let before = fs::read(&f.path).unwrap();
    for (url, name, message) in [
        (
            "https://x.invalid",
            "first",
            "You already have one called first.",
        ),
        (
            "http://x.invalid",
            "new",
            "Plain HTTP only works for localhost without --insecure.",
        ),
        (
            "https://u@x.invalid",
            "new",
            "That doesn't look like a Coolify address.",
        ),
        ("https://x.invalid", " ", "Give it a name."),
    ] {
        let mut args = add(url, name);
        args.extend(["--token", "secret", "--format", "json"]);
        let out = f.run(&args);
        assert_eq!(out.status.code(), Some(3), "{url} {name}");
        assert_eq!(json_error(&out).1, message);
    }
    // A name that starts with a dash would read as a flag later.
    let out = f.run(&[
        "context",
        "add",
        "--url",
        "https://x.invalid",
        "--name=-x",
        "--token",
        "secret",
        "--format",
        "json",
    ]);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(json_error(&out).1, "A name can't start with a dash.");
    assert_eq!(fs::read(&f.path).unwrap(), before);
}

#[test]
fn insecure_allows_a_remote_http_address() {
    let f = Fixture::new("https://two.invalid");
    let mut args = add("http://x.invalid", "new");
    args.extend(["--token", "secret", "--insecure", "--format", "json"]);
    let out = f.run(&args);
    // The address passes the checks; the lookup fails, as the host does not exist.
    assert_eq!(out.status.code(), Some(6));
    assert_eq!(json_error(&out).0, "network");
}

#[test]
fn missing_values_are_usage_errors_without_a_terminal() {
    let f = Fixture::new("https://two.invalid");
    for args in [
        &["context", "add", "--token", "t", "--name", "n"][..],
        &["context", "add", "--url", "x.example", "--name", "n"],
        &["context", "use"],
    ] {
        let out = f.run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let stderr = text(&out.stderr);
        assert!(stderr.contains("when it can't ask"), "{stderr}");
    }
}

/// Without a terminal, the name comes from the address, as the help says.
#[test]
fn the_name_comes_from_the_address() {
    let (url, server) = serve_routes(coolify_routes(), 3);
    let f = fresh();
    let out = f.run(&["context", "add", "--url", &url, "--token", "t1"]);
    server.join().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let config: Value = serde_json::from_str(&fs::read_to_string(&f.path).unwrap()).unwrap();
    assert_eq!(config["instances"][0]["name"], "local");
}

#[test]
fn missing_config_points_to_context_add() {
    let f = fresh();
    let out = f.run(&["context", "list", "--format", "json"]);
    assert_eq!(out.status.code(), Some(3));
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["error"]["hint"], "Add one with coolify context add.");
}

/// A Coolify older than the oldest supported version is added, with a
/// warning that names both versions.
#[test]
fn an_old_coolify_gets_a_warning() {
    let routes = vec![
        ("/api/health", common::response("200 OK", b"OK")),
        ("/api/v1/version", common::response("200 OK", b"4.5.2\n")),
        (
            "/api/v1/teams/current",
            common::response("200 OK", br#"{"id":0,"name":"Root Team"}"#),
        ),
    ];
    let (url, server) = serve_routes(routes, 3);
    let f = Fixture::new("https://two.invalid");
    let mut args = add(&url, "old");
    args.extend(["--token", "flag-secret"]);
    let out = f.run(&args);
    server.join().unwrap();
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout),
        "Context old added (Coolify 4.5.2, Root Team)\n"
    );
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("runs Coolify 4.5.2. This CLI supports Coolify v4.5.3 and newer."),
        "{stderr}"
    );
}
